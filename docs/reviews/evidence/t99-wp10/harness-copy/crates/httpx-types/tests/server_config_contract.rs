//! 服务端配置契约测试：默认值/JSON 形状、严格类型与范围边界、未知/只读字段、TLS 成对性、
//! `adminPort` 冲突、`apply_server_patch` 纯合并与热/重启字段集合。

use httpx_types::{
    apply_server_patch, parse_server_patch_json, validate_server_config, validate_server_patch,
    ApiError, LogLevel, ServerConfig, ServerConfigPatch, ADMIN_PORT_MAX, ADMIN_PORT_MIN,
    AUDIT_RETENTION_DAYS_MAX, AUDIT_RETENTION_DAYS_MIN, DEFAULT_ADMIN_BIND, DEFAULT_ADMIN_PORT,
    DEFAULT_AUDIT_RETENTION_DAYS, DEFAULT_LOG_LEVEL, DEFAULT_LOG_RETENTION_DAYS,
    DEFAULT_METRICS_ENABLED, DEFAULT_METRICS_INTERVAL_SECONDS, DEFAULT_METRICS_MAX_IPS,
    DEFAULT_METRICS_MAX_PATHS, DEFAULT_METRICS_RETENTION_DAYS, DEFAULT_METRICS_STORE_TOP_IPS,
    DEFAULT_METRICS_STORE_TOP_PATHS, DEFAULT_SESSION_TTL_SECONDS, LOG_RETENTION_DAYS_MAX,
    LOG_RETENTION_DAYS_MIN, METRICS_INTERVAL_SECONDS_MAX, METRICS_INTERVAL_SECONDS_MIN,
    METRICS_MAX_IPS_MAX, METRICS_MAX_IPS_MIN, METRICS_MAX_PATHS_MAX, METRICS_MAX_PATHS_MIN,
    METRICS_RETENTION_DAYS_MAX, METRICS_RETENTION_DAYS_MIN, METRICS_STORE_TOP_IPS_MAX,
    METRICS_STORE_TOP_IPS_MIN, METRICS_STORE_TOP_PATHS_MAX, METRICS_STORE_TOP_PATHS_MIN,
    SERVER_HOT_FIELDS, SERVER_READONLY_FIELDS, SERVER_RESTART_FIELDS, SERVER_VIEW_FIELDS,
    SERVER_WRITABLE_FIELDS, SESSION_TTL_SECONDS_MAX, SESSION_TTL_SECONDS_MIN,
    TLS_FILE_PATH_MAX_CHARS,
};
use serde_json::{json, Value};

/// 契约（config.md §3.1 / api-contract §4.5）的全默认 `server.json`。
fn default_document() -> Value {
    json!({
        "adminBind": "0.0.0.0",
        "adminPort": 9443,
        "tlsCertFile": null,
        "tlsKeyFile": null,
        "sessionTtlSeconds": 43200,
        "logLevel": "info",
        "logRetentionDays": 7,
        "auditRetentionDays": 90,
        "metricsEnabled": true,
        "metricsIntervalSeconds": 10,
        "metricsRetentionDays": 7,
        "metricsMaxIps": 10000,
        "metricsMaxPaths": 1000,
        "metricsStoreTopIps": 100,
        "metricsStoreTopPaths": 100
    })
}

fn with_field(base: &Value, field: &str, value: Value) -> Value {
    let mut object = base.clone();
    object[field] = value;
    object
}

fn error_fields(error: &ApiError) -> Vec<&str> {
    error
        .details
        .iter()
        .map(|detail| detail.field.as_str())
        .collect()
}

fn assert_validation_error(error: &ApiError, field: &str) {
    assert_eq!(error.status.as_u16(), 422, "{error:?}");
    assert_eq!(error.code, "VALIDATION_FAILED", "{error:?}");
    assert!(
        error_fields(error).contains(&field),
        "details must name {field:?}: {error:?}"
    );
}

#[test]
fn defaults_match_contract_constants_and_json_snapshot() {
    let config = ServerConfig::default();
    assert_eq!(config.admin_bind, DEFAULT_ADMIN_BIND);
    assert_eq!(config.admin_port, DEFAULT_ADMIN_PORT);
    assert_eq!(config.tls_cert_file, None);
    assert_eq!(config.tls_key_file, None);
    assert_eq!(config.session_ttl_seconds, DEFAULT_SESSION_TTL_SECONDS);
    assert_eq!(config.log_level, DEFAULT_LOG_LEVEL);
    assert_eq!(config.log_retention_days, DEFAULT_LOG_RETENTION_DAYS);
    assert_eq!(config.audit_retention_days, DEFAULT_AUDIT_RETENTION_DAYS);
    assert_eq!(config.metrics_enabled, DEFAULT_METRICS_ENABLED);
    assert_eq!(
        config.metrics_interval_seconds,
        DEFAULT_METRICS_INTERVAL_SECONDS
    );
    assert_eq!(
        config.metrics_retention_days,
        DEFAULT_METRICS_RETENTION_DAYS
    );
    assert_eq!(config.metrics_max_ips, DEFAULT_METRICS_MAX_IPS);
    assert_eq!(config.metrics_max_paths, DEFAULT_METRICS_MAX_PATHS);
    assert_eq!(config.metrics_store_top_ips, DEFAULT_METRICS_STORE_TOP_IPS);
    assert_eq!(
        config.metrics_store_top_paths,
        DEFAULT_METRICS_STORE_TOP_PATHS
    );
    assert_eq!(
        serde_json::to_value(&config).expect("serializable"),
        default_document()
    );
    // server.json 写盘顺序固定为契约字段顺序（结构体字段顺序）。
    let ordered = serde_json::to_string(&config).expect("serializable");
    let positions: Vec<usize> = SERVER_WRITABLE_FIELDS
        .iter()
        .map(|field| {
            ordered
                .find(&format!("\"{field}\":"))
                .unwrap_or_else(|| panic!("missing {field} in {ordered}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "field order must follow contract: {ordered}"
    );
    assert_eq!(config.validate(), Ok(()));

    assert_eq!(SERVER_WRITABLE_FIELDS.len(), 15);
    assert_eq!(
        SERVER_RESTART_FIELDS,
        ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"]
    );
    assert_eq!(SERVER_HOT_FIELDS.len(), 11);
    let mut union: Vec<&str> = SERVER_RESTART_FIELDS
        .iter()
        .chain(SERVER_HOT_FIELDS.iter())
        .copied()
        .collect();
    union.sort_unstable();
    let mut writable = SERVER_WRITABLE_FIELDS.to_vec();
    writable.sort_unstable();
    assert_eq!(
        union, writable,
        "restart + hot fields must partition the 15 writable fields"
    );
    assert_eq!(
        SERVER_READONLY_FIELDS,
        ["dataDir", "staticDir", "metricsDbPath", "version"]
    );
    assert_eq!(SERVER_VIEW_FIELDS.len(), 4);
    assert_eq!(LogLevel::ALL.len(), 5);
}

#[test]
fn deserialization_fills_missing_fields_with_defaults_and_ignores_unknown_keys() {
    let parsed: ServerConfig = serde_json::from_value(
        json!({"logLevel": "debug", "adminPort": 9555, "futureKey": [1, 2]}),
    )
    .expect("missing fields use defaults and unknown keys are ignored");
    let expected = ServerConfig {
        log_level: LogLevel::Debug,
        admin_port: 9555,
        ..ServerConfig::default()
    };
    assert_eq!(parsed, expected);
    let empty: ServerConfig =
        serde_json::from_value(json!({})).expect("empty object uses all defaults");
    assert_eq!(empty, ServerConfig::default());
    let roundtrip: ServerConfig =
        serde_json::from_value(default_document()).expect("contract defaults parse");
    assert_eq!(roundtrip, ServerConfig::default());
}

#[test]
fn typed_server_config_deserialization_is_strict_about_json_types() {
    for (field, bad) in [
        ("adminPort", json!("9443")),
        ("adminPort", json!(9443.5)),
        ("adminPort", json!(true)),
        ("adminPort", json!(null)),
        ("adminPort", json!(-1)),
        ("sessionTtlSeconds", json!("43200")),
        ("sessionTtlSeconds", json!(43200.0)),
        ("logRetentionDays", json!(null)),
        ("metricsEnabled", json!("true")),
        ("metricsEnabled", json!(1)),
        ("logLevel", json!("INFO")),
        ("logLevel", json!(1)),
        ("adminBind", json!(123)),
        ("tlsCertFile", json!(5)),
    ] {
        let value = with_field(&default_document(), field, bad.clone());
        assert!(
            serde_json::from_value::<ServerConfig>(value).is_err(),
            "typed ServerConfig must reject {field}={bad}"
        );
        let error = parse_server_patch_json(&with_field(&json!({}), field, bad.clone()))
            .expect_err("raw patch parser must reject wrong type");
        assert_validation_error(&error, field);
    }
}

#[test]
fn numeric_range_boundaries_are_enforced_for_every_writable_number_field() {
    let ranges: [(&str, u64, u64); 10] = [
        (
            "adminPort",
            u64::from(ADMIN_PORT_MIN),
            u64::from(ADMIN_PORT_MAX),
        ),
        (
            "sessionTtlSeconds",
            u64::from(SESSION_TTL_SECONDS_MIN),
            u64::from(SESSION_TTL_SECONDS_MAX),
        ),
        (
            "logRetentionDays",
            u64::from(LOG_RETENTION_DAYS_MIN),
            u64::from(LOG_RETENTION_DAYS_MAX),
        ),
        (
            "auditRetentionDays",
            u64::from(AUDIT_RETENTION_DAYS_MIN),
            u64::from(AUDIT_RETENTION_DAYS_MAX),
        ),
        (
            "metricsIntervalSeconds",
            u64::from(METRICS_INTERVAL_SECONDS_MIN),
            u64::from(METRICS_INTERVAL_SECONDS_MAX),
        ),
        (
            "metricsRetentionDays",
            u64::from(METRICS_RETENTION_DAYS_MIN),
            u64::from(METRICS_RETENTION_DAYS_MAX),
        ),
        (
            "metricsMaxIps",
            u64::from(METRICS_MAX_IPS_MIN),
            u64::from(METRICS_MAX_IPS_MAX),
        ),
        (
            "metricsMaxPaths",
            u64::from(METRICS_MAX_PATHS_MIN),
            u64::from(METRICS_MAX_PATHS_MAX),
        ),
        (
            "metricsStoreTopIps",
            u64::from(METRICS_STORE_TOP_IPS_MIN),
            u64::from(METRICS_STORE_TOP_IPS_MAX),
        ),
        (
            "metricsStoreTopPaths",
            u64::from(METRICS_STORE_TOP_PATHS_MIN),
            u64::from(METRICS_STORE_TOP_PATHS_MAX),
        ),
    ];
    let current = ServerConfig::default();
    for (field, min, max) in ranges {
        for good in [min, max] {
            let document = json!({ field: good });
            let patch = parse_server_patch_json(&document)
                .unwrap_or_else(|error| panic!("{field}={good} must be accepted: {error:?}"));
            validate_server_patch(&current, &patch, &[])
                .unwrap_or_else(|error| panic!("{field}={good} must validate: {error:?}"));
            let applied = apply_server_patch(&current, &patch);
            assert_eq!(
                serde_json::to_value(&applied).expect("serializable")[field],
                json!(good)
            );
        }
        for bad in [min - 1, max + 1] {
            let error = parse_server_patch_json(&json!({ field: bad }))
                .expect_err("value below min or above max must be rejected");
            let _ = error;
        }
    }
}

#[test]
fn numeric_bounds_and_wrong_types_report_each_field() {
    let current = ServerConfig::default();
    let ranges: [(&str, u64, u64); 10] = [
        ("adminPort", 1, 65_535),
        ("sessionTtlSeconds", 10, 604_800),
        ("logRetentionDays", 1, 365),
        ("auditRetentionDays", 1, 3_650),
        ("metricsIntervalSeconds", 1, 3_600),
        ("metricsRetentionDays", 1, 365),
        ("metricsMaxIps", 1, 1_000_000),
        ("metricsMaxPaths", 1, 1_000_000),
        ("metricsStoreTopIps", 1, 10_000),
        ("metricsStoreTopPaths", 1, 10_000),
    ];
    for (field, min, max) in ranges {
        for bad in [
            json!(min - 1),
            json!(max + 1),
            json!("10"),
            json!(10.5),
            json!(true),
            json!(null),
            json!(-1),
        ] {
            let result = parse_server_patch_json(&json!({ field: bad.clone() }));
            let error = match result {
                Ok(patch) => panic!("{field}={bad} must be rejected, got {patch:?}"),
                Err(error) => error,
            };
            assert_validation_error(&error, field);
        }
        for good in [json!(min), json!(max)] {
            let patch = parse_server_patch_json(&json!({ field: good.clone() }))
                .unwrap_or_else(|error| panic!("{field}={good} must be accepted: {error:?}"));
            assert!(
                validate_server_patch(&current, &patch, &[]).is_ok(),
                "{field}={good}"
            );
        }
    }
}

#[test]
fn enum_boolean_and_admin_bind_rules_are_strict() {
    for field in ["logLevel"] {
        for bad in [
            json!("verbose"),
            json!("INFO"),
            json!("Debug"),
            json!(""),
            json!(1),
            json!(true),
            json!(null),
        ] {
            let error = parse_server_patch_json(&json!({ field: bad.clone() }))
                .expect_err("invalid field must be rejected");
            assert_validation_error(&error, field);
        }
        for good in ["trace", "debug", "info", "warn", "error"] {
            assert!(
                parse_server_patch_json(&json!({ field: good })).is_ok(),
                "{field}={good}"
            );
        }
    }
    assert_eq!(
        "warn".parse::<LogLevel>().expect("valid level"),
        LogLevel::Warn
    );
    assert!("WARN".parse::<LogLevel>().is_err());
    assert_eq!(LogLevel::Trace.to_string(), "trace");

    for bad in [
        json!("yes"),
        json!("true"),
        json!(1),
        json!(0),
        json!(null),
        json!([]),
    ] {
        let error = parse_server_patch_json(&json!({ "metricsEnabled": bad.clone() }))
            .expect_err("invalid metricsEnabled must be rejected");
        assert_validation_error(&error, "metricsEnabled");
    }
    assert!(parse_server_patch_json(&json!({"metricsEnabled": true})).is_ok());
    assert!(parse_server_patch_json(&json!({"metricsEnabled": false})).is_ok());

    for bad in [
        "localhost",
        "0.0.0.0:80",
        "999.1.1.1",
        " 0.0.0.0",
        ":::",
        "127.0.0.1/24",
        "",
        "[::1]",
    ] {
        let error = parse_server_patch_json(&json!({ "adminBind": bad }))
            .expect_err("invalid adminBind must be rejected");
        assert_validation_error(&error, "adminBind");
    }
    for bad in [json!(123), json!(null), json!(true), json!([])] {
        let error = parse_server_patch_json(&json!({ "adminBind": bad.clone() }))
            .expect_err("invalid adminBind must be rejected");
        assert_validation_error(&error, "adminBind");
    }
    for good in ["0.0.0.0", "::", "127.0.0.1", "::1", "2001:db8::1"] {
        let patch = parse_server_patch_json(&json!({ "adminBind": good }))
            .unwrap_or_else(|error| panic!("adminBind={good} must be accepted: {error:?}"));
        assert_eq!(patch.admin_bind.as_deref(), Some(good));
        assert!(validate_server_patch(&ServerConfig::default(), &patch, &[]).is_ok());
    }
}

#[test]
fn unknown_and_read_only_fields_are_rejected_with_field_details() {
    for key in [
        "effective",
        "pendingRestart",
        "applyMode",
        "readOnly",
        "dataDir",
        "staticDir",
        "metricsDbPath",
        "version",
        "definitelyUnknown",
    ] {
        let error = parse_server_patch_json(&json!({ key: "x" }))
            .expect_err("unknown/read-only key must be rejected");
        assert_validation_error(&error, key);
    }
    let typed =
        serde_json::from_value::<ServerConfigPatch>(json!({"logLevel": "debug", "unknownKey": 1}));
    assert!(typed.is_err(), "typed patch must deny unknown fields");
    let typed_null = serde_json::from_value::<ServerConfigPatch>(json!({"logLevel": null}));
    assert!(
        typed_null.is_err(),
        "typed patch must reject null for non-nullable fields"
    );
    let typed_readonly = serde_json::from_value::<ServerConfigPatch>(json!({"dataDir": "/tmp"}));
    assert!(
        typed_readonly.is_err(),
        "typed patch must reject read-only keys"
    );
}

#[test]
fn non_object_request_bodies_are_bad_requests() {
    for body in [json!([]), json!("text"), json!(1), json!(null), json!(true)] {
        let error = parse_server_patch_json(&body).expect_err("non-object body must be rejected");
        assert_eq!(error.status.as_u16(), 400);
        assert_eq!(error.code, "BAD_REQUEST");
    }
}

#[test]
fn multiple_invalid_fields_are_reported_together() {
    let error = parse_server_patch_json(&json!({
        "logLevel": "verbose",
        "metricsIntervalSeconds": 0,
        "metricsEnabled": "yes"
    }))
    .expect_err("all three fields are invalid");
    assert_eq!(error.status.as_u16(), 422);
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert_eq!(error.message, "配置校验失败");
    let fields = error_fields(&error);
    for expected in ["logLevel", "metricsIntervalSeconds", "metricsEnabled"] {
        assert!(fields.contains(&expected), "missing {expected}: {fields:?}");
    }
    assert_eq!(
        fields.len(),
        3,
        "exactly the three invalid fields should be reported: {fields:?}"
    );
    let value = serde_json::to_value(&error).expect("serializable");
    assert_eq!(value["error"]["details"].as_array().map(Vec::len), Some(3));
}

#[test]
fn tls_fields_require_paired_submission_and_paired_final_state() {
    let current = ServerConfig::default();

    // api-contract §4.5「只给一个或最终不成对 → 422」+ QA TC-F07：即使当前两个都为 null，
    // 单独提交 tlsCertFile:null 也必须 422（TLS 字段必须成对提交），details 指向两个 TLS 字段。
    let single_null =
        parse_server_patch_json(&json!({"tlsCertFile": null})).expect("null is a valid TLS value");
    assert_eq!(single_null.tls_cert_file, Some(None));
    assert_eq!(single_null.tls_key_file, None);
    let error = validate_server_patch(&current, &single_null, &[]).expect_err(
        "TLS fields must be submitted as a pair even when the final state would stay paired",
    );
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");

    // 只给证书或只给私钥（非 null）同样 422。
    let only_cert =
        parse_server_patch_json(&json!({"tlsCertFile": "certs/server.crt"})).expect("parse path");
    let error = validate_server_patch(&current, &only_cert, &[])
        .expect_err("single non-null TLS field must be rejected");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
    let only_key =
        parse_server_patch_json(&json!({"tlsKeyFile": "certs/server.key"})).expect("parse path");
    let error = validate_server_patch(&current, &only_key, &[])
        .expect_err("single non-null TLS key must be rejected");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
    // 两个字段都出现在补丁中，但一个是 null 一个是路径 → 最终状态不成对 → 422。
    let mixed =
        parse_server_patch_json(&json!({"tlsCertFile": "certs/server.crt", "tlsKeyFile": null}))
            .expect("parse mixed pair");
    let error = validate_server_patch(&current, &mixed, &[])
        .expect_err("mixed null/non-null final state must be rejected");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");

    // 同一 PATCH 同时给出两个 null 是合法无操作（自动自签）。
    let both_null = parse_server_patch_json(&json!({"tlsCertFile": null, "tlsKeyFile": null}))
        .expect("parse pair");
    assert_eq!(both_null.tls_cert_file, Some(None));
    assert_eq!(both_null.tls_key_file, Some(None));
    assert!(validate_server_patch(&current, &both_null, &[]).is_ok());
    assert_eq!(apply_server_patch(&current, &both_null), current);

    // 成对提供证书与私钥路径合法；apply 后 values 保留原始字符串。
    let pair = parse_server_patch_json(
        &json!({"tlsCertFile": "certs/server.crt", "tlsKeyFile": "certs/server.key"}),
    )
    .expect("parse pair paths");
    validate_server_patch(&current, &pair, &[]).expect("paired TLS paths validate");
    let applied = apply_server_patch(&current, &pair);
    assert_eq!(applied.tls_cert_file.as_deref(), Some("certs/server.crt"));
    assert_eq!(applied.tls_key_file.as_deref(), Some("certs/server.key"));

    // 从已配置状态只清空证书：最终状态不成对 → 422。
    let only_cert_null =
        parse_server_patch_json(&json!({"tlsCertFile": null})).expect("parse null");
    let error =
        validate_server_patch(&applied, &only_cert_null, &[]).expect_err("unpaired final state");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");

    // 已配置状态只提交一个 TLS 字段（轮换证书或私钥）同样必须 422（必须成对提交）。
    let rotate_cert = parse_server_patch_json(&json!({"tlsCertFile": "certs/new.crt"}))
        .expect("parse new cert path");
    let error = validate_server_patch(&applied, &rotate_cert, &[]).expect_err(
        "rotating only one TLS field is rejected: TLS fields must be submitted as a pair",
    );
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
    let rotate_key = parse_server_patch_json(&json!({"tlsKeyFile": "certs/new.key"}))
        .expect("parse new key path");
    let error = validate_server_patch(&applied, &rotate_key, &[])
        .expect_err("key-only submission must be rejected");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
    // 成对提交新证书与新私钥合法；apply 后两者一起更新。
    let rotate_pair = parse_server_patch_json(
        &json!({"tlsCertFile": "certs/new.crt", "tlsKeyFile": "certs/new.key"}),
    )
    .expect("parse rotated pair");
    validate_server_patch(&applied, &rotate_pair, &[]).expect("paired rotation validates");
    let rotated = apply_server_patch(&applied, &rotate_pair);
    assert_eq!(rotated.tls_cert_file.as_deref(), Some("certs/new.crt"));
    assert_eq!(rotated.tls_key_file.as_deref(), Some("certs/new.key"));

    // 从已配置状态只把证书/私钥之一清空为 null → 最终不成对 → 422。
    let only_key_null = parse_server_patch_json(&json!({"tlsKeyFile": null})).expect("parse null");
    let error =
        validate_server_patch(&applied, &only_key_null, &[]).expect_err("unpaired final state");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
    // 成对清空两个为 null 合法，回到自动自签。
    let clear_both = parse_server_patch_json(&json!({"tlsCertFile": null, "tlsKeyFile": null}))
        .expect("parse pair null");
    validate_server_patch(&applied, &clear_both, &[]).expect("clearing both is paired");
    let cleared = apply_server_patch(&applied, &clear_both);
    assert_eq!(cleared.tls_cert_file, None);
    assert_eq!(cleared.tls_key_file, None);

    // 非法路径值在解析阶段逐字段拒绝。
    for (value, field) in [
        (json!(""), "tlsCertFile"),
        (json!("   "), "tlsCertFile"),
        (
            json!("a".repeat(TLS_FILE_PATH_MAX_CHARS + 1)),
            "tlsCertFile",
        ),
        (json!(123), "tlsCertFile"),
        (json!(true), "tlsCertFile"),
        (json!({}), "tlsCertFile"),
        (json!(""), "tlsKeyFile"),
        (json!("b".repeat(TLS_FILE_PATH_MAX_CHARS + 1)), "tlsKeyFile"),
    ] {
        let error = parse_server_patch_json(&json!({ field: value.clone() }))
            .expect_err("invalid TLS path must be rejected");
        assert_validation_error(&error, field);
    }
    // 恰好 1024 字符是合法边界。
    let max_path = "p".repeat(TLS_FILE_PATH_MAX_CHARS);
    assert!(
        parse_server_patch_json(&json!({"tlsCertFile": max_path, "tlsKeyFile": "key.pem"})).is_ok()
    );

    // 手动构造不成对配置时 validate_server_config 同样报告两个字段。
    let broken = ServerConfig {
        tls_cert_file: Some("certs/server.crt".to_owned()),
        ..ServerConfig::default()
    };
    let error = broken
        .validate()
        .expect_err("unpaired typed config must be invalid");
    assert_validation_error(&error, "tlsCertFile");
    assert_validation_error(&error, "tlsKeyFile");
}

#[test]
fn typed_patch_roundtrips_present_fields_and_apply_is_pure() {
    assert!(ServerConfigPatch::default().is_empty());
    let patch: ServerConfigPatch = serde_json::from_value(json!({
        "logLevel": "debug",
        "metricsIntervalSeconds": 1,
        "tlsCertFile": null,
        "tlsKeyFile": null
    }))
    .expect("typed patch parses");
    assert!(!patch.is_empty());
    assert_eq!(patch.log_level, Some(LogLevel::Debug));
    assert_eq!(patch.metrics_interval_seconds, Some(1));
    assert_eq!(patch.tls_cert_file, Some(None));
    let serialized = serde_json::to_value(&patch).expect("serializable");
    assert_eq!(
        serialized,
        json!({"logLevel": "debug", "metricsIntervalSeconds": 1, "tlsCertFile": null, "tlsKeyFile": null})
    );

    let current = ServerConfig::default();
    let snapshot = current.clone();
    let applied = apply_server_patch(&current, &patch);
    assert_eq!(
        current, snapshot,
        "apply_server_patch must not mutate its input"
    );
    assert_eq!(applied.log_level, LogLevel::Debug);
    assert_eq!(applied.metrics_interval_seconds, 1);
    assert_eq!(applied.admin_port, current.admin_port);
    assert_eq!(applied.tls_cert_file, None);
    assert_eq!(applied.tls_key_file, None);

    let empty = parse_server_patch_json(&json!({})).expect("empty object is a valid no-op patch");
    assert!(empty.is_empty());
    assert_eq!(apply_server_patch(&current, &empty), current);
    assert!(validate_server_patch(&current, &empty, &[9443]).is_ok());
}

#[test]
fn admin_port_conflict_is_checked_only_when_the_value_changes() {
    let current = ServerConfig::default();

    let conflict = parse_server_patch_json(&json!({"adminPort": 20001})).expect("valid port");
    let error = validate_server_patch(&current, &conflict, &[20001, 20002])
        .expect_err("conflicts with an instance port");
    assert_eq!(error.status.as_u16(), 409);
    assert_eq!(error.code, "PORT_CONFLICT");
    assert_eq!(error_fields(&error), vec!["adminPort"]);

    let conflict_with_sibling =
        parse_server_patch_json(&json!({"adminPort": 20002, "logLevel": "debug"})).expect("valid");
    assert_eq!(
        validate_server_patch(&current, &conflict_with_sibling, &[20001, 20002])
            .expect_err("conflict")
            .code,
        "PORT_CONFLICT"
    );

    let free = parse_server_patch_json(&json!({"adminPort": 9555})).expect("valid port");
    assert!(validate_server_patch(&current, &free, &[9443, 20001, 20002]).is_ok());

    // 显式提交与当前 values.adminPort 相同的值不算冲突（即使实例端口列表含该值）。
    let unchanged = parse_server_patch_json(&json!({"adminPort": 9443})).expect("valid port");
    assert!(validate_server_patch(&current, &unchanged, &[9443]).is_ok());

    // 范围错误优先于冲突检查：adminPort=0 是 422 而不是 409。
    let invalid = parse_server_patch_json(&json!({"adminPort": 0}))
        .expect_err("range check happens during parsing");
    assert_validation_error(&invalid, "adminPort");
}

#[test]
fn typed_validation_reports_range_and_bind_errors_for_every_field() {
    let valid = ServerConfig::default();
    assert!(validate_server_config(&valid).is_ok());

    let invalid_cases: Vec<(ServerConfig, &str)> = vec![
        (
            ServerConfig {
                admin_bind: "localhost".to_owned(),
                ..ServerConfig::default()
            },
            "adminBind",
        ),
        (
            ServerConfig {
                admin_port: 0,
                ..ServerConfig::default()
            },
            "adminPort",
        ),
        (
            ServerConfig {
                tls_cert_file: Some(String::new()),
                tls_key_file: Some("k.pem".to_owned()),
                ..ServerConfig::default()
            },
            "tlsCertFile",
        ),
        (
            ServerConfig {
                tls_cert_file: Some("c.pem".to_owned()),
                tls_key_file: Some(" ".to_owned()),
                ..ServerConfig::default()
            },
            "tlsKeyFile",
        ),
        (
            ServerConfig {
                session_ttl_seconds: 9,
                ..ServerConfig::default()
            },
            "sessionTtlSeconds",
        ),
        (
            ServerConfig {
                log_retention_days: 0,
                ..ServerConfig::default()
            },
            "logRetentionDays",
        ),
        (
            ServerConfig {
                log_retention_days: 366,
                ..ServerConfig::default()
            },
            "logRetentionDays",
        ),
        (
            ServerConfig {
                audit_retention_days: 0,
                ..ServerConfig::default()
            },
            "auditRetentionDays",
        ),
        (
            ServerConfig {
                audit_retention_days: 3651,
                ..ServerConfig::default()
            },
            "auditRetentionDays",
        ),
        (
            ServerConfig {
                metrics_interval_seconds: 0,
                ..ServerConfig::default()
            },
            "metricsIntervalSeconds",
        ),
        (
            ServerConfig {
                metrics_interval_seconds: 3601,
                ..ServerConfig::default()
            },
            "metricsIntervalSeconds",
        ),
        (
            ServerConfig {
                metrics_retention_days: 366,
                ..ServerConfig::default()
            },
            "metricsRetentionDays",
        ),
        (
            ServerConfig {
                metrics_max_ips: 0,
                ..ServerConfig::default()
            },
            "metricsMaxIps",
        ),
        (
            ServerConfig {
                metrics_max_ips: 1_000_001,
                ..ServerConfig::default()
            },
            "metricsMaxIps",
        ),
        (
            ServerConfig {
                metrics_max_paths: 0,
                ..ServerConfig::default()
            },
            "metricsMaxPaths",
        ),
        (
            ServerConfig {
                metrics_max_paths: 1_000_001,
                ..ServerConfig::default()
            },
            "metricsMaxPaths",
        ),
        (
            ServerConfig {
                metrics_store_top_ips: 0,
                ..ServerConfig::default()
            },
            "metricsStoreTopIps",
        ),
        (
            ServerConfig {
                metrics_store_top_ips: 10_001,
                ..ServerConfig::default()
            },
            "metricsStoreTopIps",
        ),
        (
            ServerConfig {
                metrics_store_top_paths: 0,
                ..ServerConfig::default()
            },
            "metricsStoreTopPaths",
        ),
        (
            ServerConfig {
                metrics_store_top_paths: 10_001,
                ..ServerConfig::default()
            },
            "metricsStoreTopPaths",
        ),
    ];
    for (config, field) in invalid_cases {
        let error = validate_server_config(&config).expect_err("invalid typed config must fail");
        assert_validation_error(&error, field);
        assert_eq!(error.message, "配置校验失败");
    }

    let all_valid_boundaries = ServerConfig {
        admin_bind: "::".to_owned(),
        admin_port: 1,
        tls_cert_file: Some("certs/server.crt".to_owned()),
        tls_key_file: Some("certs/server.key".to_owned()),
        session_ttl_seconds: 604_800,
        log_level: LogLevel::Trace,
        log_retention_days: 365,
        audit_retention_days: 3650,
        metrics_enabled: false,
        metrics_interval_seconds: 3600,
        metrics_retention_days: 365,
        metrics_max_ips: 1_000_000,
        metrics_max_paths: 1_000_000,
        metrics_store_top_ips: 10_000,
        metrics_store_top_paths: 10_000,
    };
    assert!(all_valid_boundaries.validate().is_ok());
    validate_server_patch(
        &ServerConfig::default(),
        &ServerConfigPatch {
            admin_bind: Some("127.0.0.1".to_owned()),
            admin_port: Some(ADMIN_PORT_MIN),
            tls_cert_file: Some(Some("certs/server.crt".to_owned())),
            tls_key_file: Some(Some("certs/server.key".to_owned())),
            session_ttl_seconds: Some(SESSION_TTL_SECONDS_MAX),
            log_level: Some(LogLevel::Error),
            ..ServerConfigPatch::default()
        },
        &[],
    )
    .expect("typed patch with valid boundaries must pass");
    let error = validate_server_patch(
        &ServerConfig::default(),
        &ServerConfigPatch {
            admin_port: Some(ADMIN_PORT_MAX),
            ..ServerConfigPatch::default()
        },
        &[ADMIN_PORT_MAX],
    )
    .expect_err("typed adminPort conflict");
    assert_eq!(error.code, "PORT_CONFLICT");
}
