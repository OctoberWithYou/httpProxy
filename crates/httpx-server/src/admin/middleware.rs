//! 认证与 CSRF 中间件（architecture §6.1/§6.3/§11.2）：
//! - `auth_middleware`：从 Cookie `httpx_admin_session` 查询会话（过期惰性清理）；缺失/未知/过期 →
//!   401 `UNAUTHENTICATED` JSON；有效则把 `Session` 克隆注入 request extensions。
//! - `csrf_layer`：只对 protected 路由的非安全方法（POST/PUT/PATCH/DELETE）要求
//!   `X-CSRF-Token == session.csrf_token`（常量时间比较）；失败 403 `CSRF_INVALID` 且不调用 handler。
//! - 中间件顺序由 Router 保证：`auth_middleware` 在外层先执行，故未认证请求优先 401（即使也缺 CSRF）。
//! - `AuthSession` 提取器从 extensions 取认证会话；`CsrfVerified` 为通过 CSRF 校验的标记扩展。

use axum::body::Body;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{CONTENT_TYPE, COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use httpx_types::ApiError;

use crate::auth::session::{parse_session_cookie, verify_csrf_token, Session};
use crate::state::AppState;

/// 统一把 [`ApiError`] 转为契约错误信封 JSON 响应（`application/json; charset=utf-8`）。
pub(crate) fn api_error_response(error: ApiError) -> Response {
    let status = error.status;
    let body = serde_json::to_vec(&error).unwrap_or_else(|_| {
        "{\"error\":{\"code\":\"INTERNAL_ERROR\",\"message\":\"内部错误\"}}"
            .as_bytes()
            .to_vec()
    });
    match Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(body))
    {
        Ok(response) => response,
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "内部错误").into_response(),
    }
}

/// 从多个 `Cookie` 头中解析管理会话 ID（忽略无值/未知 Cookie）。
pub fn session_id_from_headers(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(parse_session_cookie)
}

/// 已认证会话提取器（由 protected 路由的 `auth_middleware` 注入；handler 用 `AuthSession(session)`）。
#[derive(Clone, Debug)]
pub struct AuthSession(pub Session);

impl FromRequestParts<AppState> for AuthSession {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Session>()
            .cloned()
            .map(AuthSession)
            .ok_or_else(|| api_error_response(ApiError::unauthenticated("未登录或会话已过期")))
    }
}

/// 已通过 CSRF 校验的请求标记扩展（供需要显式证明的 handler 使用）。
#[derive(Clone, Copy, Debug)]
pub struct CsrfVerified;

fn is_unsafe_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// protected 路由外层认证中间件：校验会话并注入 `Session` 扩展；未认证直接 401 JSON，不进入后续
/// CSRF/业务 handler。
pub async fn auth_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let now = state.login_guard.now();
    let Some(session_id) = session_id_from_headers(request.headers()) else {
        return api_error_response(ApiError::unauthenticated("未登录或会话已过期"));
    };
    let Some(session) = state.sessions.query(&session_id, now).await else {
        return api_error_response(ApiError::unauthenticated("未登录或会话已过期"));
    };
    tracing::debug!(
        target: "admin",
        "admin request authenticated username={} client_ip={}",
        session.username,
        session.source_ip
    );
    request.extensions_mut().insert(session);
    next.run(request).await
}

/// protected 路由内层 CSRF 中间件（在 `auth_middleware` 之后执行）：安全方法放行；非安全方法要求
/// `X-CSRF-Token` 与会话绑定的 token 常量时间相等，失败 403 `CSRF_INVALID` 且不调用 handler；
/// 缺少会话扩展时防御性返回 401（正常情况下 auth 层已拦截）。
pub async fn csrf_layer(
    State(_state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if !is_unsafe_method(request.method()) {
        return next.run(request).await;
    }
    let Some(session) = request.extensions().get::<Session>().cloned() else {
        return api_error_response(ApiError::unauthenticated("未登录或会话已过期"));
    };
    let provided = request
        .headers()
        .get("x-csrf-token")
        .and_then(|value| value.to_str().ok());
    if !verify_csrf_token(&session.csrf_token, provided) {
        return api_error_response(ApiError::csrf_invalid("CSRF 校验失败"));
    }
    request.extensions_mut().insert(CsrfVerified);
    next.run(request).await
}

/// 构造带单个自定义头的空体/JSON 响应辅助（供 handler 使用；避免外部输入导致 panic）。
pub(crate) fn json_response_with_header(
    status: StatusCode,
    body: &serde_json::Value,
    header: Option<(&str, HeaderValue)>,
) -> Response {
    let bytes = serde_json::to_vec(body).unwrap_or_else(|_| {
        "{\"error\":{\"code\":\"INTERNAL_ERROR\",\"message\":\"内部错误\"}}"
            .as_bytes()
            .to_vec()
    });
    let mut builder = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8");
    if let Some((name, value)) = header {
        builder = builder.header(name, value);
    }
    match builder.body(Body::from(bytes)) {
        Ok(response) => response,
        Err(_) => api_error_response(ApiError::internal("内部错误")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditStore;
    use crate::auth::bans_file::{Clock, ManualClock, SystemClock};
    use crate::auth::login_guard::LoginGuard;
    use crate::auth::session::SessionStore;
    use crate::config_store::ConfigStore;
    use crate::logging::LogStore;
    use crate::state::SERVER_VERSION;
    use axum::routing::get;
    use axum::{middleware, Router};
    use chrono::{TimeZone, Utc};
    use httpx_types::ServerConfig;
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn state() -> AppState {
        let dir =
            std::env::temp_dir().join(format!("httpx-server-mw-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let guard = Arc::new(
            LoginGuard::load(dir.join("bans.json"), Arc::new(SystemClock))
                .await
                .0,
        );
        let audit = AuditStore::open(dir.join("audit.jsonl")).expect("audit");
        AppState {
            config: ConfigStore::new_for_runtime(
                ServerConfig::default(),
                dir.clone(),
                dir.clone(),
                None,
                None,
            ),
            static_files: crate::admin::static_files::StaticFiles::new(dir),
            logs: LogStore::memory(16),
            log_level: None,
            metrics: None,
            tls: None,
            sessions: SessionStore::new(),
            login_guard: guard,
            audit,
            started_at: Utc::now(),
            version: SERVER_VERSION,
            instances: None,
        }
    }

    #[tokio::test]
    async fn protected_middlewares_return_401_before_403_and_enforce_csrf() {
        let state = state().await;
        let clock = ManualClock::new(
            Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
                .single()
                .expect("ts"),
        );
        let _ = clock;
        let protected = Router::new()
            .route("/protected", get(|| async { "ok" }).post(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(state.clone(), csrf_layer))
            .layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            ));
        let app = Router::new().merge(protected).with_state(state.clone());

        // 无会话且无 CSRF → 401（不是 403）。
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/protected")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(json["error"]["code"], "UNAUTHENTICATED");

        let session = state
            .sessions
            .create(
                "127.0.0.1".parse().expect("ip"),
                600,
                state.login_guard.now(),
            )
            .await;
        let cookie = format!(
            "{}={}",
            crate::auth::session::SESSION_COOKIE_NAME,
            session.id
        );
        // 有会话但缺 CSRF → 403 CSRF_INVALID，handler 不被调用。
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/protected")
            .header(COOKIE, &cookie)
            .body(Body::empty())
            .expect("req");
        request.extensions_mut().insert(session.clone());
        let response = app.clone().oneshot(request).await.expect("resp");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(json["error"]["code"], "CSRF_INVALID");
        // 错误 token → 403。
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/protected")
                    .header(COOKIE, &cookie)
                    .header("x-csrf-token", "wrong")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        // 正确 token → 200；安全方法 GET 不要求 CSRF。
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/protected")
                    .header(COOKIE, &cookie)
                    .header("x-csrf-token", &session.csrf_token)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(response.status(), StatusCode::OK);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/protected")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(response.status(), StatusCode::OK);
        // CsrfVerified 标记/helper 基础测试。
        let _ = CsrfVerified;
        let _ = crate::auth::bans_file::SystemClock.now();
    }
}
