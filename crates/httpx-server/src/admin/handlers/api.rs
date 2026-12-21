//! WP-11 管理业务 handlers：config / instances / metrics / logs（auth、audit、bans 见 [`super::auth`]）。
//! 所有 handler 位于 protected Router（`auth_middleware` + `csrf_layer`）之后；JSON 写请求体上限 1 MiB。

use axum::body::{Body, Bytes};
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use httpx_types::{parse_instance_create_json, parse_instance_patch_json, ApiError};
use serde_json::json;
use serde_json::Value;
use uuid::Uuid;

use crate::admin::middleware::{api_error_response, json_response_with_header, AuthSession};
use crate::instances::RequestActor;
use crate::logging::{LogLevel, LogQuery, LogQueryError};
use crate::state::{AppState, PeerIp};

const MAX_BODY: usize = 1024 * 1024;

fn ok_json(status: StatusCode, body: &Value) -> Response {
    json_response_with_header(status, body, None)
}

fn body_value(bytes: &Bytes) -> Result<Value, ApiError> {
    if bytes.len() > MAX_BODY {
        return Err(ApiError::payload_too_large("请求体超过 1 MiB 限制"));
    }
    serde_json::from_slice::<Value>(bytes).map_err(|_| ApiError::bad_request("请求体不是合法 JSON"))
}

fn no_instance_manager() -> Response {
    api_error_response(ApiError::internal("实例管理器未装配"))
}

// ---------- config ----------

/// `GET /api/config`
pub async fn config_get(
    State(state): State<AppState>,
    AuthSession(_session): AuthSession,
) -> Response {
    let view = state.config.get_view();
    match serde_json::to_value(view) {
        Ok(value) => ok_json(StatusCode::OK, &value),
        Err(_) => api_error_response(ApiError::internal("配置视图序列化失败")),
    }
}

/// `PATCH /api/config`（CSRF layer 已校验；严格解析/校验/原子落盘/热 hooks/审计由 ConfigStore 完成）
pub async fn config_patch(
    State(state): State<AppState>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
    body: Bytes,
) -> Response {
    let value = match body_value(&body) {
        Ok(value) => value,
        Err(error) => return api_error_response(error),
    };
    match state
        .config
        .patch(&value, session.username, &peer.0.to_string())
        .await
    {
        Ok(view) => match serde_json::to_value(view) {
            Ok(value) => ok_json(StatusCode::OK, &value),
            Err(_) => api_error_response(ApiError::internal("配置视图序列化失败")),
        },
        Err(error) => api_error_response(error),
    }
}

// ---------- instances ----------

fn maybe_instances(state: &AppState) -> Option<std::sync::Arc<crate::instances::InstanceManager>> {
    state.instances.clone()
}

/// `GET /api/instances`
pub async fn instances_list(
    State(state): State<AppState>,
    AuthSession(_session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let items = manager.list();
    let body = json!({"items": items});
    ok_json(StatusCode::OK, &body)
}

/// `POST /api/instances`
pub async fn instances_create(
    State(state): State<AppState>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
    body: Bytes,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let value = match body_value(&body) {
        Ok(v) => v,
        Err(error) => {
            crate::instances::log_instance_failure(None, "instance.create", &error, None, "parse");
            return api_error_response(error);
        }
    };
    let req = match parse_instance_create_json(&value) {
        Ok(req) => req,
        Err(error) => {
            crate::instances::log_instance_failure(None, "instance.create", &error, None, "parse");
            return api_error_response(error);
        }
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.create(req, &actor).await {
        Ok(view) => ok_json(
            StatusCode::CREATED,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

/// `GET /api/instances/{id}`
pub async fn instances_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AuthSession(_session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    match manager.get(id) {
        Ok(view) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

/// `PATCH /api/instances/{id}`
pub async fn instances_patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
    body: Bytes,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    let value = match body_value(&body) {
        Ok(v) => v,
        Err(error) => {
            crate::instances::log_instance_failure(
                Some(id),
                "instance.update",
                &error,
                None,
                "parse",
            );
            return api_error_response(error);
        }
    };
    let patch = match parse_instance_patch_json(&value) {
        Ok(patch) => patch,
        Err(error) => {
            crate::instances::log_instance_failure(
                Some(id),
                "instance.update",
                &error,
                None,
                "parse",
            );
            return api_error_response(error);
        }
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.patch(id, &patch, &actor).await {
        Ok(view) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

/// `DELETE /api/instances/{id}` → 204 无体
pub async fn instances_delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.delete(id, &actor).await {
        Ok(()) => Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::NO_CONTENT.into_response()),
        Err(error) => api_error_response(error),
    }
}

/// `POST /api/instances/{id}/start`
pub async fn instances_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.start(id, &actor).await {
        Ok(view) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

/// `POST /api/instances/{id}/stop`
pub async fn instances_stop(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.stop(id, &actor).await {
        Ok(view) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

/// `POST /api/instances/{id}/token/rotate`
pub async fn instances_rotate(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
) -> Response {
    let Some(manager) = maybe_instances(&state) else {
        return no_instance_manager();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return api_error_response(ApiError::not_found("实例不存在"));
    };
    let actor = RequestActor::new(session.username, peer.0.to_string());
    match manager.rotate_token(id, &actor).await {
        Ok(view) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(view).unwrap_or(Value::Null),
        ),
        Err(error) => api_error_response(error),
    }
}

// ---------- metrics ----------

/// Snapshot `instanceId`: omitted, empty, or whitespace-only means global (`None`); non-empty values
/// must be a UUID (trimmed). (F-04)
fn parse_snapshot_instance_query(pairs: &[(String, String)]) -> Result<Option<Uuid>, ApiError> {
    let mut instance = None;
    for (key, value) in pairs {
        if key == "instanceId" {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                instance = None;
            } else {
                let id = Uuid::parse_str(trimmed)
                    .map_err(|_| ApiError::validation_field("instanceId", "必须是合法 UUID"))?;
                instance = Some(id);
            }
        }
    }
    Ok(instance)
}

/// History `instanceId`: omitted -> global; present (including empty/whitespace-only) must be a UUID.
fn parse_history_instance_query(pairs: &[(String, String)]) -> Result<Option<Uuid>, ApiError> {
    let mut instance = None;
    for (key, value) in pairs {
        if key == "instanceId" {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err(ApiError::validation_field("instanceId", "必须是合法 UUID"));
            }
            let id = Uuid::parse_str(trimmed)
                .map_err(|_| ApiError::validation_field("instanceId", "必须是合法 UUID"))?;
            instance = Some(id);
        }
    }
    Ok(instance)
}

/// `GET /api/metrics/snapshot[?instanceId=]`
pub async fn metrics_snapshot(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
    AuthSession(_session): AuthSession,
) -> Response {
    let Some(metrics) = state.metrics.clone() else {
        return api_error_response(ApiError::internal("指标服务未装配"));
    };
    let instance = match parse_snapshot_instance_query(&pairs) {
        Ok(id) => id,
        Err(error) => return api_error_response(error),
    };
    if let Some(id) = instance {
        if let Some(manager) = maybe_instances(&state) {
            if manager.get(id).is_err() {
                return api_error_response(ApiError::not_found("实例不存在"));
            }
        }
        match metrics.api_value(Some(id)) {
            Some(value) => ok_json(StatusCode::OK, &value),
            None => api_error_response(ApiError::not_found("实例指标快照不存在")),
        }
    } else {
        match metrics.api_value(None) {
            Some(value) => ok_json(StatusCode::OK, &value),
            None => api_error_response(ApiError::internal("指标快照暂不可用")),
        }
    }
}

/// `GET /api/metrics/history?metric=&range=&instanceId=`
pub async fn metrics_history(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
    AuthSession(_session): AuthSession,
) -> Response {
    let Some(metrics) = state.metrics.clone() else {
        return api_error_response(ApiError::internal("指标服务未装配"));
    };
    let mut metric: Option<String> = None;
    let mut range: Option<String> = None;
    let mut errors = Vec::new();
    for (key, value) in &pairs {
        match key.as_str() {
            "metric" => metric = Some(value.clone()),
            "range" => range = Some(value.clone()),
            _ => {}
        }
    }
    let instance = match parse_history_instance_query(&pairs) {
        Ok(id) => id,
        Err(error) => {
            errors.extend(error.details);
            None
        }
    };
    let Some(metric) = metric else {
        return api_error_response(ApiError::validation_field("metric", "缺少 metric 参数"));
    };
    if !errors.is_empty() {
        return api_error_response(ApiError::validation_fields(errors));
    }
    if let Some(id) = instance {
        if let Some(manager) = maybe_instances(&state) {
            if manager.get(id).is_err() {
                return api_error_response(ApiError::not_found("实例不存在"));
            }
        }
    }
    let now = Utc::now().timestamp();
    let interval = metrics.interval_seconds().min(u32::from(u16::MAX)) as u16;
    match metrics
        .store()
        .history(&metric, range.as_deref(), instance, now, interval)
    {
        Ok(response) => ok_json(
            StatusCode::OK,
            &serde_json::to_value(response).unwrap_or(Value::Null),
        ),
        Err(httpx_metrics::HistoryQueryError::InvalidMetric(message)) => {
            api_error_response(ApiError::validation_field("metric", message))
        }
        Err(httpx_metrics::HistoryQueryError::InvalidRange(message)) => {
            api_error_response(ApiError::validation_field("range", message))
        }
    }
}

// ---------- logs ----------

fn parse_log_level(raw: &str) -> Option<LogLevel> {
    match raw {
        "trace" => Some(LogLevel::Trace),
        "debug" => Some(LogLevel::Debug),
        "info" => Some(LogLevel::Info),
        "warn" => Some(LogLevel::Warn),
        "error" => Some(LogLevel::Error),
        _ => None,
    }
}

/// `GET /api/logs?limit=&cursor=&level=&q=&instanceId=&from=&to=`
pub async fn logs_query(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
    AuthSession(_session): AuthSession,
) -> Response {
    let mut query = LogQuery::default();
    for (key, value) in pairs {
        match key.as_str() {
            "limit" => match value.parse::<usize>() {
                Ok(limit) => query.limit = Some(limit),
                Err(_) => {
                    return api_error_response(ApiError::validation_field(
                        "limit",
                        "limit 必须为整数",
                    ))
                }
            },
            "cursor" => query.cursor = Some(value),
            "level" => match parse_log_level(&value) {
                Some(level) => query.level = Some(level),
                None => {
                    return api_error_response(ApiError::validation_field(
                        "level",
                        "必须是 trace/debug/info/warn/error",
                    ))
                }
            },
            "q" => query.q = Some(value),
            "instanceId" => match Uuid::parse_str(value.trim()) {
                Ok(id) => query.instance_id = Some(id.to_string()),
                Err(_) => {
                    return api_error_response(ApiError::validation_field(
                        "instanceId",
                        "必须是合法 UUID",
                    ))
                }
            },
            "from" | "to" => match DateTime::parse_from_rfc3339(&value) {
                Ok(time) => {
                    if key == "from" {
                        query.from = Some(time.with_timezone(&Utc));
                    } else {
                        query.to = Some(time.with_timezone(&Utc));
                    }
                }
                Err(_) => {
                    return api_error_response(ApiError::validation_field(
                        key,
                        "必须是 RFC3339 时间",
                    ))
                }
            },
            _ => {}
        }
    }
    match state.logs.query(&query) {
        Ok(result) => {
            let items = serde_json::to_value(&result.items).unwrap_or_else(|_| json!([]));
            let body = json!({"items": items, "nextCursor": result.next_cursor});
            json_response_with_header(StatusCode::OK, &body, None)
        }
        Err(error) => {
            let field = match error {
                LogQueryError::InvalidLimit => "limit",
                LogQueryError::InvalidCursor => "cursor",
            };
            api_error_response(ApiError::validation_field(field, error.to_string()))
        }
    }
}

/// 未知 `/api/*` 的认证感知回退：未认证 401 JSON；有效会话 404 JSON。由 router fallback 调用。
pub async fn unknown_api(state: &AppState, headers: &axum::http::HeaderMap) -> Response {
    let authenticated = match crate::admin::middleware::session_id_from_headers(headers) {
        Some(id) => state.sessions.query(&id, Utc::now()).await.is_some(),
        None => false,
    };
    if authenticated {
        api_error_response(ApiError::not_found("API 路由不存在"))
    } else {
        api_error_response(ApiError::unauthenticated("未登录或会话已过期"))
    }
}
