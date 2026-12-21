//! 认证/Bans/审计 handler（WP-09，api-contract §4.1/§4.2/§4.3/§4.6/§4.10）：
//! `POST /api/auth/login`、`GET /api/auth/session`、`POST /api/auth/logout`、`GET /api/bans`、
//! `GET /api/audit`。
//!
//! 写入顺序：登录成功 → guard attempt（Argon2 + 原子写 bans.json）→ 持久化 `auth.login.success`
//! 审计成功后才创建会话/返回 200（审计失败 500 不签发会话）；失败/封禁 → guard 已落盘 → 持久化
//! `auth.login.failure`/`auth.login.blocked` 成功后才返回 401/429（审计失败 500）；触发封禁时在
//! 审计之前**无条件**先 `sessions.remove_by_ip(ip)` 失效该 IP 全部会话（审计失败返回 500 也不跳过），
//! `Blocked` 分支同样清除该 IP 遗留会话。登出先移除会话再持久化
//! `auth.logout`，成功 204 带清除 Cookie，失败 500。口令/会话 ID/CSRF 不进入任何响应错误/日志/审计。

use std::net::IpAddr;

use axum::body::{Body, Bytes};
use axum::extract::{RawQuery, State};
use axum::http::header::{RETRY_AFTER, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::Extension;
use chrono::{DateTime, Utc};
use httpx_types::ApiError;
use serde_json::{json, Value};

use crate::admin::middleware::{api_error_response, json_response_with_header, AuthSession};
use crate::audit::{AuditAction, AuditDraft, AuditQuery, AuditQueryError, AuditResult};
use crate::auth::bans_file::canonical_ip;
use crate::auth::login_guard::{BanStage, LoginAttempt, LoginError};
use crate::auth::session::{clear_session_cookie_header, session_cookie_header};
use crate::state::{AppState, PeerIp};

const MAX_LOGIN_BODY_BYTES: usize = 1024 * 1024;

fn sanitize_actor(username: &str) -> String {
    let cleaned: String = username
        .chars()
        .filter(|ch| !ch.is_control())
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "anonymous".to_owned()
    } else {
        cleaned
    }
}

fn format_time(time: DateTime<Utc>) -> String {
    httpx_types::time::format_rfc3339_millis(time)
}

fn retry_after_seconds(until: DateTime<Utc>, now: DateTime<Utc>) -> u64 {
    let diff_ms = (until - now).num_milliseconds();
    if diff_ms <= 0 {
        1
    } else {
        ((diff_ms as u64).saturating_add(999)) / 1000
    }
}

fn retry_header(seconds: Option<u64>) -> Option<(&'static str, HeaderValue)> {
    let seconds = seconds?;
    HeaderValue::from_str(&seconds.to_string())
        .ok()
        .map(|value| (RETRY_AFTER.as_str(), value))
}

fn ban_json(
    ip: IpAddr,
    failed_count: u32,
    permanent: bool,
    locked_until: Option<DateTime<Utc>>,
    retry_after: Option<u64>,
) -> Value {
    json!({
        "ip": canonical_ip(ip).to_string(),
        "failedCount": failed_count,
        "permanent": permanent,
        "lockedUntil": if permanent { Value::Null } else { locked_until.map(format_time).map(Value::String).unwrap_or(Value::Null) },
        "retryAfterSeconds": if permanent { Value::Null } else { retry_after.map(|seconds| json!(seconds)).unwrap_or(Value::Null) },
    })
}

fn banned_error_response(
    ip: IpAddr,
    failed_count: u32,
    permanent: bool,
    locked_until: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Response {
    let retry_after = if permanent {
        None
    } else {
        locked_until.map(|until| retry_after_seconds(until, now))
    };
    let message = if permanent {
        "登录失败次数过多，当前 IP 已被永久封禁"
    } else {
        "登录失败次数过多，当前 IP 已被封禁"
    };
    let body = json!({
        "error": {"code": "IP_BANNED", "message": message},
        "ban": ban_json(ip, failed_count, permanent, locked_until, retry_after),
    });
    json_response_with_header(
        StatusCode::TOO_MANY_REQUESTS,
        &body,
        retry_header(retry_after),
    )
}

fn internal_error() -> Response {
    api_error_response(ApiError::internal("内部错误"))
}

/// `POST /api/auth/login`：手写 JSON 解析保证非法 JSON/缺字段/未知类型统一 400 BAD_REQUEST 且不计入
/// 失败次数；来源 IP 取 TCP peer（[`PeerIp`]，忽略 X-Forwarded-For）。成功/失败/封禁/审计顺序见模块文档。
pub async fn login(
    State(state): State<AppState>,
    Extension(peer): Extension<PeerIp>,
    body: Bytes,
) -> Response {
    if body.len() > MAX_LOGIN_BODY_BYTES {
        return api_error_response(ApiError::payload_too_large("请求体过大"));
    }
    let value: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => return api_error_response(ApiError::bad_request("请求体不是合法 JSON")),
    };
    let Some(object) = value.as_object() else {
        return api_error_response(ApiError::bad_request("请求体必须是 JSON object"));
    };
    let (Some(username), Some(password)) = (
        object.get("username").and_then(Value::as_str),
        object.get("password").and_then(Value::as_str),
    ) else {
        return api_error_response(ApiError::bad_request(
            "username 与 password 必须存在且为字符串",
        ));
    };
    let ip = canonical_ip(peer.0);
    let log_username = sanitize_actor(username);
    tracing::debug!(
        target: "auth",
        "admin login attempt username={} client_ip={}",
        log_username,
        ip
    );
    let attempt = match state.login_guard.attempt(ip, username, password).await {
        Ok(attempt) => attempt,
        Err(LoginError::Persist(reason)) => {
            // 只记录不含秘密的错误原因；业务状态未提交（guard 先写盘后提交）。
            tracing::error!(
                target: "auth",
                "admin login persistence failed username={} client_ip={} error={}",
                log_username,
                ip,
                reason
            );
            return internal_error();
        }
    };
    match attempt {
        LoginAttempt::Success => {
            let actor = username.to_owned();
            let draft = AuditDraft::auth(
                actor.clone(),
                ip.to_string(),
                AuditAction::AuthLoginSuccess,
                AuditResult::Success,
                json!({"username": actor}),
            );
            if let Err(error) = state.audit.append(draft).await {
                tracing::error!(target: "auth", error = %error, "auth.login.success 审计写入失败，不签发会话");
                return internal_error();
            }
            let now = state.login_guard.now();
            let ttl = state.config.values().session_ttl_seconds;
            let session = state.sessions.create(ip, ttl, now).await;
            let body = json!({
                "user": {"username": "admin", "role": "admin"},
                "csrfToken": session.csrf_token,
                "expiresAt": format_time(session.expires_at),
            });
            let cookie = session_cookie_header(&session.id, ttl);
            let header = HeaderValue::from_str(&cookie)
                .ok()
                .map(|value| (SET_COOKIE.as_str(), value));
            tracing::info!(
                target: "auth",
                "admin login success username={} client_ip={}",
                log_username,
                ip
            );
            json_response_with_header(StatusCode::OK, &body, header)
        }
        LoginAttempt::Failed {
            failed_count,
            remaining,
            triggered,
            stage,
            locked_until,
            permanent,
        } => {
            // 触发封禁必须无条件立即失效该 IP 全部会话（纯内存、不会失败）；放在审计之前，确保
            // 即使审计写失败返回 500，该 IP 旧会话也已失效（不得等审计成功）。
            if triggered {
                state.sessions.remove_by_ip(ip).await;
            }
            let mut detail = json!({
                "failedCount": failed_count,
                "triggeredBan": triggered,
            });
            if triggered {
                detail["banStage"] = json!(stage.map(BanStage::as_str));
                detail["lockedUntil"] = match locked_until {
                    Some(time) => Value::String(format_time(time)),
                    None => Value::Null,
                };
            }
            let draft = AuditDraft::auth(
                sanitize_actor(username),
                ip.to_string(),
                AuditAction::AuthLoginFailure,
                AuditResult::Failure,
                detail,
            );
            if let Err(error) = state.audit.append(draft).await {
                tracing::error!(target: "auth", error = %error, "auth.login.failure 审计写入失败");
                return internal_error();
            }
            tracing::warn!(
                target: "auth",
                "admin login failed username={} client_ip={} failed_count={} remaining={} triggered={} locked_until={} permanent={}",
                log_username,
                ip,
                failed_count,
                remaining,
                triggered,
                locked_until.map(format_time).unwrap_or_else(|| "none".to_owned()),
                permanent
            );
            if triggered {
                banned_error_response(
                    ip,
                    failed_count,
                    permanent,
                    locked_until,
                    state.login_guard.now(),
                )
            } else {
                let body = json!({
                    "error": {"code": "INVALID_CREDENTIALS", "message": "用户名或密码错误"},
                    "failedCount": failed_count,
                    "remainingAttempts": remaining,
                });
                json_response_with_header(StatusCode::UNAUTHORIZED, &body, None)
            }
        }
        LoginAttempt::Blocked { ban } => {
            // 已封禁 IP 的任何尝试（包括锁定期内正确口令）也清除其遗留会话，防御性收敛。
            state.sessions.remove_by_ip(ip).await;
            let permanent = ban.is_permanent();
            let locked_until = if permanent { None } else { ban.banned_until };
            let detail = json!({
                "failedCount": ban.failed_count,
                "permanent": permanent,
                "lockedUntil": locked_until.map(format_time).map(Value::String).unwrap_or(Value::Null),
            });
            let draft = AuditDraft::auth(
                sanitize_actor(username),
                ip.to_string(),
                AuditAction::AuthLoginBlocked,
                AuditResult::Denied,
                detail,
            );
            if let Err(error) = state.audit.append(draft).await {
                tracing::error!(target: "auth", error = %error, "auth.login.blocked 审计写入失败");
                return internal_error();
            }
            tracing::warn!(
                target: "auth",
                "admin login blocked username={} client_ip={} failed_count={} locked_until={} permanent={} retry_after={}",
                log_username,
                ip,
                ban.failed_count,
                locked_until.map(format_time).unwrap_or_else(|| "none".to_owned()),
                permanent,
                locked_until
                    .map(|until| retry_after_seconds(until, state.login_guard.now()))
                    .unwrap_or(0)
            );
            banned_error_response(
                ip,
                ban.failed_count,
                permanent,
                locked_until,
                state.login_guard.now(),
            )
        }
    }
}

/// `GET /api/auth/session`（公共端点，自行校验 Cookie）：有效会话 200 契约体，无效/过期 401
/// `UNAUTHENTICATED` JSON（过期项在查询时惰性移除）。
pub async fn session_info(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let now = state.login_guard.now();
    let Some(session_id) = crate::admin::middleware::session_id_from_headers(&headers) else {
        return api_error_response(ApiError::unauthenticated("未登录或会话已过期"));
    };
    let Some(session) = state.sessions.query(&session_id, now).await else {
        return api_error_response(ApiError::unauthenticated("未登录或会话已过期"));
    };
    let body = json!({
        "authenticated": true,
        "user": {"username": "admin", "role": "admin"},
        "csrfToken": session.csrf_token,
        "expiresAt": format_time(session.expires_at),
    });
    json_response_with_header(StatusCode::OK, &body, None)
}

/// `POST /api/auth/logout`（protected：先认证后 CSRF）：移除当前会话 → 持久化 `auth.logout` 审计 →
/// 204 空体 + 清除 Cookie；审计失败 500（会话已移除但不返回成功）。其他会话不受影响。
pub async fn logout(
    State(state): State<AppState>,
    Extension(peer): Extension<PeerIp>,
    AuthSession(session): AuthSession,
) -> Response {
    let _ = state.sessions.remove(&session.id).await;
    let draft = AuditDraft::new(
        "admin",
        canonical_ip(peer.0).to_string(),
        AuditAction::AuthLogout,
        "auth",
        AuditResult::Success,
        json!({}),
    );
    if let Err(error) = state.audit.append(draft).await {
        tracing::error!(target: "auth", error = %error, "auth.logout 审计写入失败");
        return internal_error();
    }
    tracing::info!(
        target: "auth",
        "admin logout username=admin client_ip={}",
        canonical_ip(peer.0)
    );
    let builder = Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header(SET_COOKIE, clear_session_cookie_header());
    match builder.body(Body::empty()) {
        Ok(response) => response,
        Err(_) => internal_error(),
    }
}

/// `GET /api/bans`（protected）：返回当前内存生效封禁视图（`active`/`stage` 派生、排序由 guard 完成）。
pub async fn bans(State(state): State<AppState>, AuthSession(_session): AuthSession) -> Response {
    Json(state.login_guard.snapshot_view().await).into_response()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_query(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes.get(index + 1).copied().and_then(hex_value);
                let low = bytes.get(index + 2).copied().and_then(hex_value);
                if let (Some(high), Some(low)) = (high, low) {
                    out.push((high << 4) | low);
                    index += 3;
                } else {
                    out.push(b'%');
                    index += 1;
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_query_pairs(raw: Option<&str>) -> Vec<(String, String)> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode_query(key), percent_decode_query(value)),
            None => (percent_decode_query(pair), String::new()),
        })
        .collect()
}

/// `GET /api/audit`（protected）：解析查询参数（limit/cursor/action/result/q/from/to；非法 → 422
/// VALIDATION_FAILED，`details[0].field` 为参数名），从 [`crate::audit::AuditStore`] 查询内存索引
/// 并返回 `{items, nextCursor}`。
pub async fn audit_query(
    State(state): State<AppState>,
    RawQuery(raw_query): RawQuery,
    AuthSession(_session): AuthSession,
) -> Response {
    let pairs = decode_query_pairs(raw_query.as_deref());
    let query = match AuditQuery::from_pairs(&pairs) {
        Ok(query) => query,
        Err(error) => return query_error_response(error),
    };
    match state.audit.query(&query).await {
        Ok(result) => {
            let items = serde_json::to_value(&result.items).unwrap_or_else(|_| json!([]));
            let body = json!({"items": items, "nextCursor": result.next_cursor});
            json_response_with_header(StatusCode::OK, &body, None)
        }
        Err(error) => query_error_response(error),
    }
}

fn query_error_response(error: AuditQueryError) -> Response {
    api_error_response(ApiError::validation_field(error.field(), error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::router::build_router;
    use crate::admin::static_files::StaticFiles;
    use crate::audit::AuditStore;
    use crate::auth::bans_file::{parse_bans, serialize_bans, BanRecord, Clock, ManualClock};
    use crate::auth::login_guard::LoginGuard;
    use crate::auth::session::{parse_session_cookie, SessionStore, SESSION_COOKIE_NAME};
    use crate::config_store::ConfigStore;
    use crate::logging::LogStore;
    use crate::state::SERVER_VERSION;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::header::{COOKIE, SET_COOKIE};
    use axum::http::Method;
    use axum::http::Request;
    use axum::Router;
    use chrono::TimeZone;
    use httpx_types::ServerConfig;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tower::ServiceExt;

    const TEST_PASSWORD: &str = "Liang12123";

    struct TestApp {
        state: AppState,
        router: Router,
        clock: Arc<ManualClock>,
        dir: PathBuf,
    }

    async fn test_app(ttl: u32) -> TestApp {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-auth-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let clock = Arc::new(ManualClock::new(
            Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
                .single()
                .expect("ts"),
        ));
        let (guard, warnings) = LoginGuard::load(dir.join("bans.json"), clock.clone()).await;
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        let config = ConfigStore::new_for_runtime(
            ServerConfig {
                session_ttl_seconds: ttl,
                ..ServerConfig::default()
            },
            dir.clone(),
            dir.join("web"),
            Some("127.0.0.1".to_owned()),
            Some(19443),
        );
        let state = AppState {
            config,
            static_files: StaticFiles::new(dir.join("web")),
            logs: LogStore::memory(256),
            log_level: None,
            metrics: None,
            tls: None,
            sessions: SessionStore::new(),
            login_guard: Arc::new(guard),
            audit: AuditStore::open(dir.join("audit.jsonl")).expect("audit store"),
            started_at: Utc::now(),
            version: SERVER_VERSION,
            instances: None,
        };
        let router = build_router(state.clone());
        TestApp {
            state,
            router,
            clock,
            dir,
        }
    }

    fn request(
        method: Method,
        uri: &str,
        body: Option<&str>,
        cookie: Option<&str>,
        csrf: Option<&str>,
        ip: &str,
    ) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if body.is_some() {
            builder = builder.header(CONTENT_TYPE, "application/json");
        }
        if let Some(cookie) = cookie {
            builder = builder.header(COOKIE, cookie);
        }
        if let Some(csrf) = csrf {
            builder = builder.header("x-csrf-token", csrf);
        }
        let mut req = builder
            .body(Body::from(body.unwrap_or("").to_owned()))
            .expect("request");
        req.extensions_mut()
            .insert(PeerIp(ip.parse::<IpAddr>().expect("ip")));
        req
    }

    async fn send(app: &TestApp, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let response = app.router.clone().oneshot(req).await.expect("oneshot");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .expect("body")
            .to_vec();
        (status, headers, bytes)
    }

    async fn login(
        app: &TestApp,
        ip: &str,
        username: &str,
        password: &str,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let body = json!({"username": username, "password": password}).to_string();
        send(
            app,
            request(Method::POST, "/api/auth/login", Some(&body), None, None, ip),
        )
        .await
    }

    async fn json_of(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).expect("JSON response")
    }

    fn set_cookie_id(headers: &HeaderMap) -> Option<String> {
        headers
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_session_cookie)
    }

    async fn successful_login(app: &TestApp, ip: &str) -> (String, String, Value) {
        let (status, headers, bytes) = login(app, ip, "admin", TEST_PASSWORD).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "body={}",
            String::from_utf8_lossy(&bytes)
        );
        let id = set_cookie_id(&headers).expect("session cookie");
        let body = json_of(&bytes).await;
        let csrf = body["csrfToken"].as_str().expect("csrf token").to_owned();
        (format!("{SESSION_COOKIE_NAME}={id}"), csrf, body)
    }

    async fn audit_events(app: &TestApp) -> Vec<Value> {
        let events = app
            .state
            .audit
            .query(&AuditQuery::default())
            .await
            .expect("audit query")
            .items;
        serde_json::to_value(events)
            .expect("json events")
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn malformed_or_missing_login_fields_return_400_without_count_or_audit() {
        let app = test_app(10).await;
        for body in [
            "not-json",
            "[]",
            "\"admin\"",
            "{}",
            "{\"username\":\"admin\"}",
            "{\"password\":\"x\"}",
            "{\"username\":1,\"password\":\"x\"}",
            "{\"username\":\"admin\",\"password\":null}",
        ] {
            let (status, headers, bytes) = send(
                &app,
                request(
                    Method::POST,
                    "/api/auth/login",
                    Some(body),
                    None,
                    None,
                    "127.0.0.1",
                ),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "body={body}");
            assert!(headers.get(SET_COOKIE).is_none());
            let json = json_of(&bytes).await;
            assert_eq!(json["error"]["code"], "BAD_REQUEST");
            assert!(!String::from_utf8_lossy(&bytes).contains(TEST_PASSWORD));
        }
        assert_eq!(
            app.state.login_guard.record_count().await,
            0,
            "400 must not count"
        );
        assert!(app.state.audit.is_empty().await, "400 must not audit");
        assert!(!fs::read_to_string(app.state.login_guard.path())
            .expect("bans file")
            .contains("failedCount"));
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn login_success_returns_contract_cookie_session_with_ttl_and_audits_before_response() {
        let app = test_app(10).await;
        let (status, headers, bytes) = login(&app, "127.0.0.1", "admin", TEST_PASSWORD).await;
        assert_eq!(status, StatusCode::OK);
        let body = json_of(&bytes).await;
        assert_eq!(body["user"], json!({"username": "admin", "role": "admin"}));
        assert_eq!(body["csrfToken"].as_str().expect("csrf").len(), 64);
        assert_eq!(body["expiresAt"], json!("2026-12-21T12:00:10.000Z"));
        let cookie = headers
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .expect("Set-Cookie");
        assert!(
            cookie.contains("httpx_admin_session=")
                && cookie.contains("; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=10"),
            "cookie={cookie}"
        );
        let id = set_cookie_id(&headers).expect("session id");
        assert!(
            !String::from_utf8_lossy(&bytes).contains(&id),
            "session ID must not appear in response body"
        );
        assert_eq!(app.state.login_guard.record_count().await, 0);

        let events = audit_events(&app).await;
        assert_eq!(
            events.len(),
            1,
            "audit must already be persisted before login response: {events:?}"
        );
        assert_eq!(events[0]["action"], "auth.login.success");
        assert_eq!(events[0]["result"], "success");
        assert_eq!(events[0]["actor"], "admin");
        assert_eq!(events[0]["sourceIp"], "127.0.0.1");
        assert_eq!(events[0]["target"], "auth");
        assert_eq!(events[0]["detail"], json!({"username": "admin"}));

        // GET /api/auth/session 自校验 Cookie。
        let cookie_pair = format!("{SESSION_COOKIE_NAME}={id}");
        let (status, _, session_bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&cookie_pair),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let session = json_of(&session_bytes).await;
        assert_eq!(session["authenticated"], true);
        assert_eq!(
            session["user"],
            json!({"username": "admin", "role": "admin"})
        );
        assert_eq!(session["csrfToken"], body["csrfToken"]);
        assert_eq!(session["expiresAt"], body["expiresAt"]);
        for (label, cookie_opt) in [
            ("missing", None),
            ("unknown", Some("httpx_admin_session=deadbeef")),
        ] {
            let (status, _, bytes) = send(
                &app,
                request(
                    Method::GET,
                    "/api/auth/session",
                    None,
                    cookie_opt,
                    None,
                    "127.0.0.1",
                ),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{label}");
            assert_eq!(json_of(&bytes).await["error"]["code"], "UNAUTHENTICATED");
        }

        // 口令/会话/CSRF 不得出现在审计文件。
        let audit_text = fs::read_to_string(app.state.audit.path()).expect("audit file");
        for secret in [
            TEST_PASSWORD,
            id.as_str(),
            body["csrfToken"].as_str().expect("csrf"),
        ] {
            assert!(
                !audit_text.contains(secret),
                "audit file leaked secret {secret}"
            );
        }

        // 注入时钟推进到 >= expiresAt：会话过期 401，惰性清理移除。
        let before = app.clock.now();
        app.clock.advance(chrono::Duration::seconds(11));
        assert!(app.clock.now() >= before + chrono::Duration::seconds(10));
        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&cookie_pair),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&bytes).await["error"]["code"], "UNAUTHENTICATED");
        assert_eq!(
            app.state.sessions.len().await,
            0,
            "expired session lazily removed"
        );
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn failed_and_locked_logins_return_401_429_with_audit_retry_after_and_session_invalidation(
    ) {
        let app = test_app(300).await;
        let (cookie, _old_csrf, _) = successful_login(&app, "127.0.0.1").await;
        for n in 1..=4u32 {
            let (status, headers, bytes) = login(&app, "127.0.0.1", "admin", "wrong").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert!(headers.get(SET_COOKIE).is_none());
            let body = json_of(&bytes).await;
            assert_eq!(body["error"]["code"], "INVALID_CREDENTIALS");
            assert_eq!(body["failedCount"], n);
            assert_eq!(body["remainingAttempts"], 5 - n);
            assert!(!String::from_utf8_lossy(&bytes).contains(TEST_PASSWORD));
        }
        // 触发封禁前，既有会话仍有效。
        let (status, _, _) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, headers, bytes) = login(&app, "127.0.0.1", "admin", "wrong").await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()),
            Some("60")
        );
        let body = json_of(&bytes).await;
        assert_eq!(body["error"]["code"], "IP_BANNED");
        assert_eq!(body["ban"]["ip"], "127.0.0.1");
        assert_eq!(body["ban"]["failedCount"], 5);
        assert_eq!(body["ban"]["permanent"], false);
        assert_eq!(body["ban"]["lockedUntil"], "2026-12-21T12:01:00.000Z");
        assert_eq!(body["ban"]["retryAfterSeconds"], 60);

        let events = audit_events(&app).await;
        let last = events.first().expect("latest audit");
        assert_eq!(last["action"], "auth.login.failure");
        assert_eq!(last["result"], "failure");
        assert_eq!(last["detail"]["failedCount"], 5);
        assert_eq!(last["detail"]["triggeredBan"], true);
        assert_eq!(last["detail"]["banStage"], "1m");
        assert_eq!(last["detail"]["lockedUntil"], "2026-12-21T12:01:00.000Z");

        // 触发封禁失效该 IP 全部会话（旧 Cookie 立即 401）。
        let (status, _, _) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "ban trigger must invalidate existing sessions for the IP"
        );

        // 即使锁定期内手动遗留了同 IP 会话，任何锁定尝试（含正确口令）也必须清除它。
        let lingering = app
            .state
            .sessions
            .create("127.0.0.1".parse().expect("ip"), 300, app.clock.now())
            .await;
        let lingering_cookie = format!("{SESSION_COOKIE_NAME}={}", lingering.id);
        let (status, _, _) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&lingering_cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // 锁定期内正确口令同样 429，不计数不延长；审计 auth.login.blocked。
        app.clock.advance(chrono::Duration::seconds(30));
        let (status, headers, bytes) = login(&app, "127.0.0.1", "admin", TEST_PASSWORD).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()),
            Some("30")
        );
        let body = json_of(&bytes).await;
        assert_eq!(body["ban"]["failedCount"], 5);
        assert_eq!(body["ban"]["lockedUntil"], "2026-12-21T12:01:00.000Z");
        assert_eq!(body["ban"]["retryAfterSeconds"], 30);
        let records = app.state.login_guard.records_snapshot().await;
        assert_eq!(records[0].failed_count, 5);
        assert_eq!(
            records[0].banned_until,
            Some(
                Utc.with_ymd_and_hms(2026, 12, 21, 12, 1, 0)
                    .single()
                    .expect("ts")
            )
        );
        let events = audit_events(&app).await;
        let blocked = events.first().expect("blocked audit");
        assert_eq!(blocked["action"], "auth.login.blocked");
        assert_eq!(blocked["result"], "denied");
        assert_eq!(blocked["actor"], "admin");
        assert_eq!(blocked["detail"]["failedCount"], 5);
        assert_eq!(blocked["detail"]["permanent"], false);
        assert_eq!(blocked["detail"]["lockedUntil"], "2026-12-21T12:01:00.000Z");
        let (status, _, _) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&lingering_cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "Blocked login must clear lingering sessions for the locked IP"
        );

        // 到期边界后可继续累计：第 6 次失败返回 401。
        app.clock.advance(chrono::Duration::seconds(30));
        let (status, _, bytes) = login(&app, "127.0.0.1", "admin", "wrong").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let body = json_of(&bytes).await;
        assert_eq!(body["failedCount"], 6);
        assert_eq!(body["remainingAttempts"], 4);

        // 永久封禁（外部编辑加载）→ 429 永久 ban 对象、无 Retry-After、审计 blocked 永久。
        let permanent_ip = "203.0.113.50".parse::<IpAddr>().expect("ip");
        let mut records = BTreeMap::new();
        records.insert(
            permanent_ip,
            BanRecord {
                ip: permanent_ip,
                failed_count: 15,
                permanent: true,
                banned_until: None,
                updated_at: app.clock.now(),
            },
        );
        fs::write(
            app.state.login_guard.path(),
            serialize_bans(&records, app.clock.now()),
        )
        .expect("write external bans");
        assert!(matches!(
            app.state.login_guard.reload_once().await,
            crate::auth::login_guard::BanReloadOutcome::Loaded { record_count: 1 }
        ));
        let (status, headers, bytes) = login(&app, "203.0.113.50", "admin", TEST_PASSWORD).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(
            headers.get(RETRY_AFTER).is_none(),
            "permanent ban has no Retry-After"
        );
        let body = json_of(&bytes).await;
        assert_eq!(body["error"]["code"], "IP_BANNED");
        assert_eq!(
            body["ban"],
            json!({"ip":"203.0.113.50","failedCount":15,"permanent":true,"lockedUntil":null,"retryAfterSeconds":null})
        );
        let events = audit_events(&app).await;
        let blocked = events.first().expect("permanent blocked audit");
        assert_eq!(blocked["action"], "auth.login.blocked");
        assert_eq!(blocked["detail"]["permanent"], true);
        assert_eq!(blocked["detail"]["lockedUntil"], Value::Null);
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn logout_enforces_auth_then_csrf_and_persists_audit_and_clear_cookie() {
        let app = test_app(300).await;
        let (cookie, csrf, _) = successful_login(&app, "127.0.0.1").await;
        // 未认证且无 CSRF → 401（认证优先于 CSRF）。
        let (status, _, bytes) = send(
            &app,
            request(
                Method::POST,
                "/api/auth/logout",
                None,
                None,
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(&bytes).await["error"]["code"], "UNAUTHENTICATED");
        // 已认证但缺/错 CSRF → 403 CSRF_INVALID，不执行登出。
        for csrf_header in [None, Some("wrong-token")] {
            let (status, _, bytes) = send(
                &app,
                request(
                    Method::POST,
                    "/api/auth/logout",
                    None,
                    Some(&cookie),
                    csrf_header,
                    "127.0.0.1",
                ),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(json_of(&bytes).await["error"]["code"], "CSRF_INVALID");
            let (status, _, _) = send(
                &app,
                request(
                    Method::GET,
                    "/api/auth/session",
                    None,
                    Some(&cookie),
                    None,
                    "127.0.0.1",
                ),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "CSRF failure must not logout");
        }
        let events_before = audit_events(&app).await;
        assert_eq!(events_before.len(), 1);
        let (status, headers, bytes) = send(
            &app,
            request(
                Method::POST,
                "/api/auth/logout",
                None,
                Some(&cookie),
                Some(&csrf),
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(bytes.is_empty());
        let set_cookie = headers
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .expect("clear cookie header");
        assert_eq!(
            set_cookie,
            "httpx_admin_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0"
        );
        let events = audit_events(&app).await;
        assert_eq!(events.len(), 2);
        let logout_event = events.first().expect("latest audit");
        assert_eq!(logout_event["action"], "auth.logout");
        assert_eq!(logout_event["actor"], "admin");
        assert_eq!(logout_event["result"], "success");
        assert_eq!(logout_event["target"], "auth");
        assert_eq!(logout_event["detail"], json!({}));
        let (status, _, _) = send(
            &app,
            request(
                Method::GET,
                "/api/auth/session",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn audit_and_bans_endpoints_require_session_and_validate_audit_queries() {
        let app = test_app(300).await;
        for uri in ["/api/audit", "/api/bans"] {
            let (status, _, bytes) = send(
                &app,
                request(Method::GET, uri, None, None, None, "127.0.0.1"),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "uri={uri}");
            assert_eq!(json_of(&bytes).await["error"]["code"], "UNAUTHENTICATED");
        }
        // 造 3 条审计：登录成功、登出、再登录成功。
        let (cookie1, csrf1, _) = successful_login(&app, "127.0.0.1").await;
        let (status, _, _) = send(
            &app,
            request(
                Method::POST,
                "/api/auth/logout",
                None,
                Some(&cookie1),
                Some(&csrf1),
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (cookie, _csrf, _) = successful_login(&app, "127.0.0.1").await;

        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/audit",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let body = json_of(&bytes).await;
        let items = body["items"].as_array().expect("items array");
        assert_eq!(items.len(), 3);
        assert_eq!(body["nextCursor"], Value::Null);
        assert!(items[0]["id"].as_u64() > items[1]["id"].as_u64());
        assert_eq!(items[0]["action"], "auth.login.success");
        assert_eq!(items[1]["action"], "auth.logout");
        assert_eq!(items[0]["sourceIp"], "127.0.0.1");
        assert!(items[0]["ts"].as_str().is_some_and(|ts| ts.ends_with('Z')));

        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/audit?action=auth.logout",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let filtered = json_of(&bytes).await;
        assert_eq!(filtered["items"].as_array().expect("filtered").len(), 1);
        assert_eq!(filtered["items"][0]["action"], "auth.logout");

        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/audit?limit=1",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let mut page = json_of(&bytes).await;
        let mut collected = Vec::new();
        loop {
            let items = page["items"].as_array().expect("page items");
            assert_eq!(items.len(), 1);
            collected.push(items[0]["id"].as_u64().expect("id"));
            let next = page["nextCursor"].as_str().map(str::to_owned);
            if let Some(cursor) = next {
                let uri = format!("/api/audit?limit=1&cursor={cursor}");
                let (status, _, bytes) = send(
                    &app,
                    request(Method::GET, &uri, None, Some(&cookie), None, "127.0.0.1"),
                )
                .await;
                assert_eq!(status, StatusCode::OK);
                page = json_of(&bytes).await;
            } else {
                break;
            }
        }
        assert_eq!(
            collected,
            vec![3, 2, 1],
            "audit pagination newest first without gaps/duplicates"
        );

        for (query, field) in [
            ("limit=0", "limit"),
            ("limit=501", "limit"),
            ("limit=x", "limit"),
            ("action=unknown.action", "action"),
            ("result=ok", "result"),
            ("from=nope", "from"),
            ("to=nope", "to"),
            ("cursor=bad!", "cursor"),
        ] {
            let uri = format!("/api/audit?{query}");
            let (status, _, bytes) = send(
                &app,
                request(Method::GET, &uri, None, Some(&cookie), None, "127.0.0.1"),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "query={query}");
            let json = json_of(&bytes).await;
            assert_eq!(json["error"]["code"], "VALIDATION_FAILED", "query={query}");
            assert_eq!(json["error"]["details"][0]["field"], field, "query={query}");
        }

        // /api/bans：空记录视图为 200 {records: [], lastLoadedAt}。
        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/bans",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let bans = json_of(&bytes).await;
        assert_eq!(bans["records"], json!([]));
        assert!(bans["lastLoadedAt"]
            .as_str()
            .is_some_and(|ts| ts.ends_with(".000Z")));

        // 外部记录 active/stage/排序：failedCount desc, ip asc。
        let now = app.clock.now();
        let mut records = BTreeMap::new();
        for (ip, count, permanent, until) in [
            (
                "203.0.113.9",
                5u32,
                false,
                Some(now + chrono::Duration::seconds(60)),
            ),
            (
                "203.0.113.2",
                10u32,
                false,
                Some(now + chrono::Duration::seconds(600)),
            ),
            (
                "203.0.113.7",
                5u32,
                false,
                Some(now - chrono::Duration::seconds(1)),
            ),
        ] {
            let parsed: IpAddr = ip.parse().expect("ip");
            records.insert(
                parsed,
                BanRecord {
                    ip: parsed,
                    failed_count: count,
                    permanent,
                    banned_until: until,
                    updated_at: now,
                },
            );
        }
        fs::write(app.state.login_guard.path(), serialize_bans(&records, now))
            .expect("external write");
        assert!(matches!(
            app.state.login_guard.reload_once().await,
            crate::auth::login_guard::BanReloadOutcome::Loaded { record_count: 3 }
        ));
        let (status, _, bytes) = send(
            &app,
            request(
                Method::GET,
                "/api/bans",
                None,
                Some(&cookie),
                None,
                "127.0.0.1",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let bans = json_of(&bytes).await;
        let list = bans["records"].as_array().expect("records");
        assert_eq!(
            list.iter()
                .map(|r| r["ip"].as_str().expect("ip"))
                .collect::<Vec<_>>(),
            vec!["203.0.113.2", "203.0.113.7", "203.0.113.9"]
        );
        assert_eq!(list[0]["stage"], "ban_10m");
        assert_eq!(list[0]["active"], true);
        assert_eq!(list[0]["bannedUntil"], json!("2026-12-21T12:10:00.000Z"));
        assert_eq!(list[1]["stage"], "ban_1m");
        assert_eq!(list[1]["active"], false);
        assert_eq!(list[2]["stage"], "ban_1m");
        assert_eq!(list[2]["active"], true);

        // 审计/错误响应不泄露口令、会话 ID 或 CSRF。
        let audit_text = fs::read_to_string(app.state.audit.path()).expect("audit file");
        assert!(!audit_text.contains(TEST_PASSWORD));
        assert!(!audit_text.contains(&cookie));
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban(
    ) {
        let app = test_app(300).await;
        let (cookie, _csrf, _) = successful_login(&app, "127.0.0.1").await;
        for n in 1..=4u32 {
            let (status, _, _) = login(&app, "127.0.0.1", "admin", "wrong").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "failure {n}");
        }
        assert_eq!(
            app.state.audit.len().await,
            5,
            "login success + 4 failure audits"
        );
        assert_eq!(app.state.audit.next_id().await, 6);
        // 让触发封禁这一次的审计写盘失败：guard 已原子落盘 count=5/60s 锁；handler 必须 500。
        app.state.audit.inject_next_write_failure().await;
        let (status, headers, bytes) = login(&app, "127.0.0.1", "admin", "wrong").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(headers.get(SET_COOKIE).is_none());
        let body = json_of(&bytes).await;
        assert_eq!(body["error"]["code"], "INTERNAL_ERROR");
        assert!(!String::from_utf8_lossy(&bytes).contains(TEST_PASSWORD));
        assert_eq!(
            app.state.audit.len().await,
            5,
            "failed audit append must not enter memory"
        );
        assert_eq!(
            app.state.audit.next_id().await,
            6,
            "failed audit append must not advance id"
        );

        // 即使审计写失败，触发封禁也必须已无条件失效该 IP 旧会话：protected API 必须 401。
        for uri in ["/api/auth/session", "/api/bans", "/api/audit"] {
            let (status, _, _) = send(
                &app,
                request(Method::GET, uri, None, Some(&cookie), None, "127.0.0.1"),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "old session must be gone for {uri}"
            );
        }
        // bans.json 已记录封禁（与内存一致）。
        let ip: IpAddr = "127.0.0.1".parse().expect("ip");
        let disk = parse_bans(&fs::read(app.state.login_guard.path()).expect("bans file"))
            .expect("valid bans.json");
        assert_eq!(disk[&ip].failed_count, 5);
        assert!(!disk[&ip].permanent);
        assert_eq!(
            disk[&ip].banned_until,
            Some(app.clock.now() + chrono::Duration::seconds(60))
        );

        // 下一次锁定尝试（正确口令）仍 429 并成功写 blocked 审计（id=6，未被失败 append 污染）。
        let (status, _, _) = login(&app, "127.0.0.1", "admin", TEST_PASSWORD).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        let events = audit_events(&app).await;
        assert_eq!(events.len(), 6);
        assert_eq!(events[0]["id"], 6);
        assert_eq!(events[0]["action"], "auth.login.blocked");
        assert_eq!(events[0]["detail"]["failedCount"], 5);
        let _ = fs::remove_dir_all(&app.dir);
    }

    #[tokio::test]
    async fn startup_cleanup_then_login_writes_success_audit_to_disk_and_survives_restart() {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-auth-startup-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(dir.join("audit")).expect("create audit dir");
        let audit_path = dir.join("audit").join("audit.jsonl");
        let old_event = crate::audit::AuditEvent {
            id: 1,
            ts: Utc::now() - chrono::Duration::days(10),
            actor: "admin".to_owned(),
            source_ip: "127.0.0.1".to_owned(),
            action: "auth.logout".to_owned(),
            target: "auth".to_owned(),
            result: AuditResult::Success,
            detail: json!({}),
        };
        fs::write(
            &audit_path,
            format!(
                "{}\n",
                serde_json::to_string(&old_event).expect("old event")
            ),
        )
        .expect("seed old audit");
        let audit = AuditStore::open(&audit_path).expect("open seeded audit");
        assert_eq!(audit.next_id().await, 2);
        let removed = audit
            .cleanup_retention(7, Utc::now())
            .await
            .expect("startup first cleanup");
        assert_eq!(removed, 1);

        let clock = Arc::new(ManualClock::new(
            Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
                .single()
                .expect("ts"),
        ));
        let (guard, warnings) = LoginGuard::load(dir.join("bans.json"), clock.clone()).await;
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        let config = ConfigStore::new_for_runtime(
            ServerConfig {
                session_ttl_seconds: 300,
                ..ServerConfig::default()
            },
            dir.clone(),
            dir.join("web"),
            Some("127.0.0.1".to_owned()),
            Some(19443),
        );
        let state = AppState {
            config,
            static_files: StaticFiles::new(dir.join("web")),
            logs: LogStore::memory(64),
            log_level: None,
            metrics: None,
            tls: None,
            sessions: SessionStore::new(),
            login_guard: Arc::new(guard),
            audit: audit.clone(),
            started_at: Utc::now(),
            version: SERVER_VERSION,
            instances: None,
        };
        let router = build_router(state.clone());
        let app = TestApp {
            state,
            router,
            clock,
            dir: dir.clone(),
        };
        let (status, _, bytes) = login(&app, "127.0.0.1", "admin", TEST_PASSWORD).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "login body={}",
            String::from_utf8_lossy(&bytes)
        );

        // 启动首清重写文件后，新登录审计必须写入当前 audit.jsonl（新句柄），旧过期事件不再存在。
        let disk = fs::read_to_string(&audit_path).expect("read audit.jsonl after login");
        assert!(
            disk.contains("\"action\":\"auth.login.success\""),
            "login success must be on disk after startup cleanup: {disk}"
        );
        assert!(
            disk.contains("\"id\":2"),
            "login event id continues after retained old id1 was cleaned: {disk}"
        );
        assert!(!disk.contains("\"id\":1"));

        drop(app);
        drop(audit);
        let reopened = AuditStore::open(&audit_path).expect("restart audit store");
        assert_eq!(
            reopened.next_id().await,
            3,
            "next id continues after restart"
        );
        let items = reopened
            .query(&AuditQuery::default())
            .await
            .expect("query reopened")
            .items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 2);
        assert_eq!(items[0].action, "auth.login.success");
        let appended = reopened
            .append(AuditDraft::auth(
                "admin",
                "127.0.0.1",
                AuditAction::AuthLogout,
                AuditResult::Success,
                json!({}),
            ))
            .await
            .expect("append after restart");
        assert_eq!(appended.id, 3);
        let disk = fs::read_to_string(&audit_path).expect("read audit.jsonl after restart append");
        assert!(
            disk.contains("\"id\":3"),
            "append after restart persisted: {disk}"
        );
        drop(reopened);
        let _ = fs::remove_dir_all(&dir);
    }
}
