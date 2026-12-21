//! 管理 Router 骨架（WP-08）：`GET /api/health` 公共健康检查；其余 `/api*` 暂返回 404 JSON 骨架
//! （认证/会话/CSRF 与业务 API 由 WP-09/WP-11 在此 Router 上装配）；非 `/api` 路径交给
//! [`super::static_files::StaticFiles`] 静态托管 + SPA/RSC 回退。最外层统一加 [`security_headers`] 安全头。
//!
//! 注意：本骨架**不**对 `/api/*` 提供认证；WP-08 验收仅要求 health 与未知 `/api/*` 404 骨架。

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::{middleware, Router};

use super::handlers::auth::{audit_query, bans, login, logout, session_info};
use super::middleware::{auth_middleware, csrf_layer};
use super::security_headers::security_headers;
use crate::state::AppState;

/// 构造管理 Router（`Router<()>`，已带 AppState 与安全头中间件）：
/// - public：`GET /api/health`、`POST /api/auth/login`、`GET /api/auth/session`（自行校验 Cookie）；
/// - protected（先 `auth_middleware` 后 `csrf_layer`）：`POST /api/auth/logout`、`GET /api/bans`、
///   `GET /api/audit`；
/// - 其余非 `/api` 路径静态托管/SPA 回退；未知 `/api*` 保持 WP-08 的 404 JSON 骨架（认证装配后的
///   未知路由 401/404 口径由 WP-11 统一收口）。
pub fn build_router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/auth/logout", post(logout))
        .route("/api/bans", get(bans))
        .route("/api/audit", get(audit_query))
        .layer(middleware::from_fn_with_state(state.clone(), csrf_layer))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));
    Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/login", post(login))
        .route("/api/auth/session", get(session_info))
        .merge(protected)
        .fallback(api_or_static_fallback)
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "version": crate::state::SERVER_VERSION,
    }))
}

async fn api_or_static_fallback(State(state): State<AppState>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    if path == "/api" || path.starts_with("/api/") {
        return api_not_found();
    }
    state.static_files.serve(request.method(), &path).await
}

/// 未知 `/api/*` 的 404 骨架（JSON 错误信封；WP-09/11 装配认证后未认证应返回 401 JSON）。
fn api_not_found() -> Response {
    let body = serde_json::json!({
        "error": {
            "code": "NOT_FOUND",
            "message": "API 路由不存在"
        }
    })
    .to_string();
    match Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(body))
    {
        Ok(response) => response,
        Err(_) => Response::new(Body::empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_store::ConfigStore;
    use crate::logging::LogStore;
    use axum::http::header::COOKIE;
    use axum::http::Request as HttpRequest;
    use chrono::Utc;
    use httpx_types::ServerConfig;
    use std::fs;
    use std::path::PathBuf;
    use tower::ServiceExt;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-router-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    async fn test_state(static_dir: PathBuf) -> AppState {
        let data_dir = static_dir.join("data");
        fs::create_dir_all(&data_dir).expect("create data dir");
        let (guard, _) = crate::auth::login_guard::LoginGuard::load(
            data_dir.join("bans.json"),
            std::sync::Arc::new(crate::auth::bans_file::SystemClock),
        )
        .await;
        let config = ConfigStore::new_for_runtime(
            ServerConfig::default(),
            data_dir.clone(),
            static_dir.clone(),
            Some("127.0.0.1".to_owned()),
            Some(19443),
        );
        AppState {
            config,
            static_files: crate::admin::static_files::StaticFiles::new(static_dir),
            logs: LogStore::memory(64),
            log_level: None,
            metrics: None,
            tls: None,
            sessions: crate::auth::session::SessionStore::new(),
            login_guard: std::sync::Arc::new(guard),
            audit: crate::audit::AuditStore::open(data_dir.join("audit.jsonl"))
                .expect("open test audit store"),
            started_at: Utc::now(),
            version: crate::state::SERVER_VERSION,
        }
    }

    fn request(method: &str, uri: &str) -> HttpRequest<Body> {
        HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(COOKIE.as_str(), "httpx_admin_session=not-a-real-session")
            .body(Body::empty())
            .expect("build request")
    }

    fn assert_security_headers(response: &Response) {
        let headers = response.headers();
        assert_eq!(
            headers
                .get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers.get("x-frame-options").and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        assert_eq!(
            headers.get("referrer-policy").and_then(|v| v.to_str().ok()),
            Some("no-referrer")
        );
        assert!(headers.get("access-control-allow-origin").is_none());
        assert!(headers.get("access-control-allow-credentials").is_none());
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
            .await
            .expect("read body");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[tokio::test]
    async fn health_is_public_json_with_version_and_security_headers() {
        let dir = temp_dir("health");
        fs::write(dir.join("index.html"), "<html>INDEX</html>").expect("index");
        let router = build_router(test_state(dir.clone()).await);
        let response = router
            .clone()
            .oneshot(request("GET", "/api/health"))
            .await
            .expect("health");
        assert_eq!(response.status(), StatusCode::OK);
        assert_security_headers(&response);
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            content_type.starts_with("application/json"),
            "content-type={content_type}"
        );
        let body = body_string(response).await;
        let json: serde_json::Value = serde_json::from_str(&body).expect("health JSON");
        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert!(!json["version"].as_str().unwrap_or("").is_empty());
        // 静态根与 SPA 路由回退均可用并带安全头。
        let static_response = router
            .clone()
            .oneshot(request("GET", "/"))
            .await
            .expect("static root");
        assert_eq!(static_response.status(), StatusCode::OK);
        assert_security_headers(&static_response);
        let html = body_string(static_response).await;
        assert_eq!(html, "<html>INDEX</html>");
        let spa = router
            .clone()
            .oneshot(request("GET", "/deep/link"))
            .await
            .expect("spa");
        assert_eq!(spa.status(), StatusCode::OK);
        assert_eq!(body_string(spa).await, "<html>INDEX</html>");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn unknown_api_is_404_json_skeleton_and_missing_next_payload_never_falls_back() {
        let dir = temp_dir("api404");
        fs::write(dir.join("index.html"), "<html>INDEX-MARKER</html>").expect("index");
        let router = build_router(test_state(dir.clone()).await);
        for uri in ["/api", "/api/does-not-exist", "/api/instances"] {
            let response = router
                .clone()
                .oneshot(request("GET", uri))
                .await
                .expect("api 404");
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "uri={uri}");
            assert_security_headers(&response);
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(
                content_type.starts_with("application/json"),
                "uri={uri} content-type={content_type}"
            );
            let body = body_string(response).await;
            let json: serde_json::Value = serde_json::from_str(&body).expect("JSON error envelope");
            assert_eq!(json["error"]["code"], "NOT_FOUND");
            assert!(!body.contains("INDEX-MARKER"));
        }
        let missing_rsc = router
            .clone()
            .oneshot(request("GET", "/__next.AB.MISSING.txt"))
            .await
            .expect("rsc 404");
        assert_eq!(missing_rsc.status(), StatusCode::NOT_FOUND);
        assert_security_headers(&missing_rsc);
        assert!(!body_string(missing_rsc).await.contains("INDEX-MARKER"));

        let traversal = router
            .clone()
            .oneshot(request("GET", "/%2e%2e/secret.txt"))
            .await
            .expect("traversal");
        assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
        assert_security_headers(&traversal);

        let post_static = router
            .clone()
            .oneshot(request("POST", "/"))
            .await
            .expect("post static");
        assert_eq!(post_static.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            post_static
                .headers()
                .get("allow")
                .and_then(|v| v.to_str().ok()),
            Some("GET, HEAD")
        );
        assert_security_headers(&post_static);
        let _ = fs::remove_dir_all(&dir);
    }
}
