//! 管理 Router 骨架（WP-08）：`GET /api/health` 公共健康检查；其余 `/api*` 暂返回 404 JSON 骨架
//! （认证/会话/CSRF 与业务 API 由 WP-09/WP-11 在此 Router 上装配）；非 `/api` 路径交给
//! [`super::static_files::StaticFiles`] 静态托管 + SPA/RSC 回退。最外层统一加 [`security_headers`] 安全头。
//!
//! 注意：本骨架**不**对 `/api/*` 提供认证；WP-08 验收仅要求 health 与未知 `/api/*` 404 骨架。

use std::future::poll_fn;
use std::pin::Pin;
use std::time::{Duration, Instant};

use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, LOCATION};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{any, get, post};
use axum::{middleware, Router};

use super::handlers::api::{
    config_get, config_patch, instances_create, instances_delete, instances_get, instances_list,
    instances_patch, instances_rotate, instances_start, instances_stop, logs_query,
    metrics_history, metrics_snapshot, unknown_api,
};
use super::handlers::auth::{audit_query, bans, login, logout, session_info};
use super::middleware::{auth_middleware, csrf_layer};
use super::security_headers::security_headers;
use crate::state::AppState;

const MAX_API_BODY: usize = 1024 * 1024;
/// 单个管理 API 请求体读取的总时间预算（包括流式丢弃超限 body 的时间）；超时记录 warn 并返回
/// JSON 413，不无界占用连接/任务。
const MAX_BODY_READ_BUDGET: Duration = Duration::from_secs(5);
/// 单个请求最多读取/丢弃的 body 字节预算（含合法 ≤1 MiB 业务体与超限后丢弃量）。预算内完成流式
/// 丢弃后让标准客户端收到 JSON 413；超过预算记录 warn 并提前 413/关闭连接。
const MAX_DISCARD_BODY_BYTES: u64 = 64 * 1024 * 1024;
/// 单次轮询失败/超时的内部读取结果。
enum BodyReadOutcome {
    /// body 完整读取且 ≤1 MiB，重建后交业务 handler。
    Complete(Body),
    /// body 已完整流式读取，但长度超过 1 MiB 业务上限（缓冲已释放）。
    TooLarge,
    /// 超过时间/尺寸预算或读取失败；已记录原因，返回 JSON 413。
    BudgetExceeded,
}

/// 构造管理 Router（`Router<()>`，已带 AppState 与安全头中间件）：
/// - public：`GET /api/health`、`POST /api/auth/login`、`GET /api/auth/session`（自行校验 Cookie）；
/// - protected（先 `auth_middleware` 后 `csrf_layer`）：`POST /api/auth/logout`、`GET /api/bans`、
///   `GET /api/audit`；
/// - 其余非 `/api` 路径静态托管/SPA 回退；未知 `/api*` 保持 WP-08 的 404 JSON 骨架（认证装配后的
///   未知路由 401/404 口径由 WP-11 统一收口）。
pub fn build_router(state: AppState) -> Router {
    // Public routes keep a public 405 fallback (Allow + JSON envelope, no auth/CSRF layers).
    let public = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/login", post(login))
        .route("/api/auth/session", get(session_info))
        .method_not_allowed_fallback(method_not_allowed);
    // Protected routes use `any(fallback)` (skip axum's automatic Allow insertion) so the fallback
    // lives inside csrf/auth layers: 401/403 never leak Allow; only auth+CSRF pass returns our 405.
    let protected = Router::new()
        .route(
            "/api/auth/logout",
            any(protected_method_not_allowed).post(logout),
        )
        .route("/api/bans", any(protected_method_not_allowed).get(bans))
        .route(
            "/api/audit",
            any(protected_method_not_allowed).get(audit_query),
        )
        .route(
            "/api/config",
            any(protected_method_not_allowed)
                .get(config_get)
                .patch(config_patch),
        )
        .route(
            "/api/instances",
            any(protected_method_not_allowed)
                .get(instances_list)
                .post(instances_create),
        )
        .route(
            "/api/instances/{id}",
            any(protected_method_not_allowed)
                .get(instances_get)
                .patch(instances_patch)
                .delete(instances_delete),
        )
        .route(
            "/api/instances/{id}/start",
            any(protected_method_not_allowed).post(instances_start),
        )
        .route(
            "/api/instances/{id}/stop",
            any(protected_method_not_allowed).post(instances_stop),
        )
        .route(
            "/api/instances/{id}/token/rotate",
            any(protected_method_not_allowed).post(instances_rotate),
        )
        .route(
            "/api/metrics/snapshot",
            any(protected_method_not_allowed).get(metrics_snapshot),
        )
        .route(
            "/api/metrics/history",
            any(protected_method_not_allowed).get(metrics_history),
        )
        .route(
            "/api/logs",
            any(protected_method_not_allowed).get(logs_query),
        )
        .layer(middleware::from_fn_with_state(state.clone(), csrf_layer))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));
    Router::new()
        .merge(public)
        .merge(protected)
        .fallback(api_or_static_fallback)
        .layer(middleware::from_fn(api_body_limit))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

/// Unified management JSON body guard (F-01 / F-103-01).
///
/// Body frames are read incrementally via `http_body::Body::poll_frame`. Up to `MAX_API_BODY`
/// bytes are buffered for business handlers (exact 1 MiB included). As soon as the accumulated
/// length exceeds 1 MiB the buffered `Vec` is dropped and every remaining frame is discarded in a
/// streaming fashion — memory stays O(1) (one frame + at most ~1 MiB before overflow) and no
/// `to_bytes(..., 16 MiB)` full-body buffering is ever performed. Oversize bodies are drained to
/// the end within an explicit time/size budget so a standard client can finish sending and read
/// the JSON 413 `PAYLOAD_TOO_LARGE` response; exceeding the budget logs a warning and returns 413
/// early. Any body read error is also mapped to JSON 413 (never axum's plain-text default).
async fn api_body_limit(request: Request, next: Next) -> Response {
    let is_api = {
        let path = request.uri().path();
        path == "/api" || path.starts_with("/api/")
    };
    if !is_api {
        return next.run(request).await;
    }
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let (parts, body) = request.into_parts();
    match read_api_body_limited(body, declared, &method, &path).await {
        BodyReadOutcome::Complete(body) => {
            let request = Request::from_parts(parts, body);
            next.run(request).await
        }
        BodyReadOutcome::TooLarge => api_error_response(httpx_types::ApiError::payload_too_large(
            "请求体超过 1 MiB 限制",
        )),
        BodyReadOutcome::BudgetExceeded => api_error_response(
            httpx_types::ApiError::payload_too_large("请求体超过 1 MiB 限制或读取失败"),
        ),
    }
}

/// 读取/流式丢弃管理 JSON body（O(1) 帧级内存）：
/// - 不超过 1 MiB：累加到 Vec（最多 1 MiB）并在结束后重建 Body 交业务 handler；
/// - 超过 1 MiB：立即丢弃已缓冲数据并将后续帧直接丢弃（不累计），在 5s / 64 MiB 预算内读完 body
///   后返回 TooLarge（让标准客户端完整发送并读到 JSON 413）；超过预算或读取失败记录 warn 并返回
///   BudgetExceeded。
async fn read_api_body_limited(
    mut body: Body,
    declared: Option<u64>,
    method: &str,
    path: &str,
) -> BodyReadOutcome {
    let deadline = Instant::now() + MAX_BODY_READ_BUDGET;
    if let Some(declared) = declared {
        if declared > MAX_DISCARD_BODY_BYTES {
            tracing::warn!(
                method,
                path,
                declared,
                budget_bytes = MAX_DISCARD_BODY_BYTES,
                budget_ms = MAX_BODY_READ_BUDGET.as_millis() as u64,
                "管理 API 请求体超过读取预算，提前返回 413 并关闭连接"
            );
            return BodyReadOutcome::BudgetExceeded;
        }
    }
    // Content-Length 已明确 >1 MiB 时不分配业务缓冲；否则最多缓冲 1 MiB。
    let mut buffer: Option<Vec<u8>> =
        if declared.is_some_and(|declared| declared > MAX_API_BODY as u64) {
            None
        } else {
            Some(Vec::new())
        };
    let mut total: u64 = 0;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            tracing::warn!(
                method,
                path,
                total,
                budget_ms = MAX_BODY_READ_BUDGET.as_millis() as u64,
                "管理 API 请求体读取超过时间预算，关闭连接"
            );
            return BodyReadOutcome::BudgetExceeded;
        }
        let frame =
            tokio::time::timeout(remaining, poll_fn(|cx| Pin::new(&mut body).poll_frame(cx))).await;
        let frame = match frame {
            Err(_) => {
                tracing::warn!(
                    method,
                    path,
                    total,
                    budget_ms = MAX_BODY_READ_BUDGET.as_millis() as u64,
                    "管理 API 请求体读取超时，关闭连接"
                );
                return BodyReadOutcome::BudgetExceeded;
            }
            Ok(None) => break,
            Ok(Some(Err(_))) => {
                tracing::warn!(method, path, total, "管理 API 请求体读取失败，返回 413");
                return BodyReadOutcome::BudgetExceeded;
            }
            Ok(Some(Ok(frame))) => frame,
        };
        let Ok(data) = frame.into_data() else {
            // trailers/non-data frames do not contribute body bytes; stream them away.
            continue;
        };
        if data.is_empty() {
            continue;
        }
        total = total.saturating_add(data.len() as u64);
        if total > MAX_DISCARD_BODY_BYTES {
            tracing::warn!(
                method,
                path,
                total,
                budget_bytes = MAX_DISCARD_BODY_BYTES,
                "管理 API 请求体超过读取/丢弃字节预算，关闭连接"
            );
            return BodyReadOutcome::BudgetExceeded;
        }
        if buffer.is_some() && total > MAX_API_BODY as u64 {
            // 超限：立即释放 ≤1 MiB 业务缓冲，后续帧仅流式丢弃（当前 data 在循环末释放）。
            buffer = None;
        } else if let Some(bytes) = buffer.as_mut() {
            bytes.extend_from_slice(&data);
        }
        // buffer == None 时 data 在这里被丢弃；从不 accumulate 超限 body。
    }
    match buffer {
        Some(bytes) => BodyReadOutcome::Complete(Body::from(bytes)),
        None => BodyReadOutcome::TooLarge,
    }
}

fn api_error_response(error: httpx_types::ApiError) -> Response {
    super::middleware::api_error_response(error)
}

/// 受保护已知路径的允许方法（含 GET 路由的隐式 HEAD），用于在方法分发前执行 401→403→405。
fn protected_allow(path: &str) -> Option<&'static str> {
    match path {
        "/api/auth/logout" => Some("POST"),
        "/api/bans"
        | "/api/audit"
        | "/api/metrics/snapshot"
        | "/api/metrics/history"
        | "/api/logs" => Some("GET,HEAD"),
        "/api/config" => Some("GET,HEAD,PATCH"),
        "/api/instances" => Some("GET,HEAD,POST"),
        _ => {
            let rest = path.strip_prefix("/api/instances/")?;
            let parts: Vec<&str> = rest.split('/').collect();
            match parts.as_slice() {
                [id] if !id.is_empty() => Some("GET,HEAD,PATCH,DELETE"),
                [id, "start"] | [id, "stop"] if !id.is_empty() => Some("POST"),
                [id, "token", "rotate"] if !id.is_empty() => Some("POST"),
                _ => None,
            }
        }
    }
}

fn method_not_allowed_with_allow(allow: &'static str) -> Response {
    let mut response =
        api_error_response(httpx_types::ApiError::method_not_allowed("HTTP 方法不允许"));
    if let Ok(value) = axum::http::HeaderValue::from_str(allow) {
        response
            .headers_mut()
            .insert(axum::http::header::ALLOW, value);
    }
    response
}

/// 受保护路径不支持方法的 fallback（位于 auth+csrf 层内）。因通过 `any(...)` 注册跳过 axum 自动
/// Allow 注入，401/403 响应不泄露 Allow；只有认证与 CSRF 均通过后才返回带 Allow 的 405 JSON。
async fn protected_method_not_allowed(request: Request) -> Response {
    let allow = protected_allow(request.uri().path()).unwrap_or("GET,HEAD");
    method_not_allowed_with_allow(allow)
}

async fn method_not_allowed() -> Response {
    super::middleware::api_error_response(httpx_types::ApiError::method_not_allowed(
        "HTTP 方法不允许",
    ))
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "version": crate::state::SERVER_VERSION,
    }))
}

/// 极简登录页（未登录时由服务端直接返回）：不依赖任何外部/静态资源，全部内联；不出现产品/代理/
/// 隧道等特征文案。登录成功（`/api/auth/login` 200 + Set-Cookie）后跳转 `/`，由已认证的静态托管
/// 继续加载前端页面。
const MINIMAL_LOGIN_HTML: &str = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>登录 · 服务管理平台</title>
<style>
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#f1f5f9;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;color:#0f172a}
.card{width:min(380px,92vw);background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:32px 28px;box-shadow:0 10px 30px rgba(15,23,42,.08)}
h1{font-size:20px;margin:0 0 6px;font-weight:600}
.sub{font-size:13px;color:#64748b;margin:0 0 22px}
label{display:block;font-size:13px;font-weight:500;margin:14px 0 6px}
input{width:100%;height:40px;padding:0 12px;border:1px solid #cbd5e1;border-radius:8px;font-size:14px;outline:none}
input:focus{border-color:#2563eb;box-shadow:0 0 0 3px rgba(37,99,235,.12)}
button{width:100%;height:42px;margin-top:22px;border:0;border-radius:8px;background:#2563eb;color:#fff;font-size:15px;font-weight:500;cursor:pointer}
button:disabled{opacity:.6;cursor:not-allowed}
.err{display:none;margin-top:14px;padding:10px 12px;border-radius:8px;background:#fef2f2;color:#b91c1c;font-size:13px;line-height:1.5;word-break:break-word}
</style>
</head>
<body>
<main class="card">
<h1>服务管理平台</h1>
<p class="sub">请使用账号登录</p>
<form id="f" novalidate>
<label for="u">用户名</label>
<input id="u" name="username" autocomplete="username" required>
<label for="p">密码</label>
<input id="p" name="password" type="password" autocomplete="current-password" required>
<button id="b" type="submit">登录</button>
<div id="e" class="err" role="alert"></div>
</form>
</main>
<script>
(function(){
  var f=document.getElementById('f'),u=document.getElementById('u'),p=document.getElementById('p'),b=document.getElementById('b'),e=document.getElementById('e');
  function show(msg){e.textContent=msg;e.style.display='block';}
  f.addEventListener('submit',function(ev){
    ev.preventDefault();
    e.style.display='none';
    if(!u.value.trim()||!p.value){show('请输入用户名和密码');return;}
    b.disabled=true;
    fetch('/api/auth/login',{method:'POST',headers:{'Content-Type':'application/json'},credentials:'same-origin',body:JSON.stringify({username:u.value,password:p.value})})
      .then(function(r){return r.json().catch(function(){return null;}).then(function(j){return {ok:r.ok,status:r.status,j:j};});})
      .then(function(res){
        if(res.ok){window.location.replace('/');return;}
        var j=res.j||{};
        var err=j.error||{};
        var msg=err.message||'登录失败，请稍后重试';
        if(res.status===401&&err.code==='INVALID_CREDENTIALS'&&j.remainingAttempts!=null){msg+='（剩余尝试次数：'+j.remainingAttempts+'）';}
        show(msg);
        b.disabled=false;
      })
      .catch(function(){show('网络错误，请稍后重试');b.disabled=false;});
  });
})();
</script>
</body>
</html>
"#;

/// 未登录时返回极简登录页（GET 带正文；HEAD 仅响应头；其它方法交给静态处理返回 405）。
fn minimal_login_response(method: &Method) -> Response {
    let builder = Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header(CONTENT_LENGTH, MINIMAL_LOGIN_HTML.len().to_string());
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(MINIMAL_LOGIN_HTML)
    };
    builder.body(body).unwrap_or_else(|_| {
        Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::empty())
            .expect("static error response")
    })
}

/// 未登录静态资源：导航请求重定向到 `/login`；资源请求返回 401（不泄露 web/out 内容/目录信息）。
fn unauthenticated_static_response(wants_html: bool) -> Response {
    if wants_html {
        return Response::builder()
            .status(StatusCode::SEE_OTHER)
            .header(LOCATION, "/login")
            .header(CACHE_CONTROL, "no-store")
            .header(CONTENT_LENGTH, "0")
            .body(Body::empty())
            .unwrap_or_else(|_| {
                Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(Body::empty())
                    .expect("static error response")
            });
    }
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from("Unauthorized\n"))
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .expect("static error response")
        })
}

/// 根据 Cookie 中的会话 ID 校验当前管理会话是否有效（与 protected API 同一 SessionStore/时钟）。
async fn has_valid_admin_session(state: &AppState, headers: &axum::http::HeaderMap) -> bool {
    let Some(session_id) = super::middleware::session_id_from_headers(headers) else {
        return false;
    };
    let now = state.login_guard.now();
    state.sessions.query(&session_id, now).await.is_some()
}

async fn api_or_static_fallback(State(state): State<AppState>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    if path == "/api" || path.starts_with("/api/") {
        return unknown_api(&state, request.headers()).await;
    }
    let method = request.method().clone();
    if has_valid_admin_session(&state, request.headers()).await {
        return state.static_files.serve(&method, &path).await;
    }
    // 未认证：`/login` 提供自包含极简登录页；其余页面/静态资源一律不放行。
    if path == "/login" || path == "/login/" {
        if method == Method::GET || method == Method::HEAD {
            return minimal_login_response(&method);
        }
        return state.static_files.serve(&method, &path).await;
    }
    let wants_html = request
        .headers()
        .get(ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/html"));
    unauthenticated_static_response(wants_html && (method == Method::GET || method == Method::HEAD))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_store::ConfigStore;
    use crate::logging::LogStore;
    use axum::body::Body;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::header::COOKIE;
    use axum::http::Request as HttpRequest;
    use axum::http::StatusCode;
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
            instances: None,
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

    fn authed_request(method: &str, uri: &str, cookie: &str) -> HttpRequest<Body> {
        HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(COOKIE.as_str(), cookie)
            .body(Body::empty())
            .expect("build authenticated request")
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
        let state = test_state(dir.clone()).await;
        let session = state
            .sessions
            .create("127.0.0.1".parse().expect("ip"), 43_200, Utc::now())
            .await;
        let cookie = format!("httpx_admin_session={}", session.id);
        let router = build_router(state);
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

        // 未登录：导航请求重定向到 /login，不返回 index.html。
        let nav = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/instances")
                    .header(axum::http::header::ACCEPT.as_str(), "text/html")
                    .body(Body::empty())
                    .expect("nav request"),
            )
            .await
            .expect("unauth nav");
        assert_eq!(nav.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            nav.headers().get(LOCATION).and_then(|v| v.to_str().ok()),
            Some("/login")
        );
        assert_security_headers(&nav);

        // 未登录：静态资源返回 401，不泄露 index.html。
        let asset = router
            .clone()
            .oneshot(request("GET", "/_next/static/chunks/app.js"))
            .await
            .expect("unauth asset");
        assert_eq!(asset.status(), StatusCode::UNAUTHORIZED);
        assert_security_headers(&asset);
        let asset_body = body_string(asset).await;
        assert!(!asset_body.contains("INDEX"));
        assert!(!asset_body.contains("/_next"));

        // 未登录 /login：自包含极简登录页（无外部资源、无产品/代理/隧道特征词）。
        let login = router
            .clone()
            .oneshot(request("GET", "/login"))
            .await
            .expect("login page");
        assert_eq!(login.status(), StatusCode::OK);
        assert_security_headers(&login);
        let login_html = body_string(login).await;
        assert!(login_html.contains("/api/auth/login"));
        assert!(login_html.contains("服务管理平台"));
        assert!(!login_html.contains("httpProxy"));
        assert!(!login_html.contains("代理"));
        assert!(!login_html.contains("隧道"));
        assert!(!login_html.contains("<script src"));
        assert!(!login_html.contains("<link"));
        assert!(!login_html.contains("_next"));

        // 已登录：静态根与 SPA 路由回退均可用并带安全头。
        let static_response = router
            .clone()
            .oneshot(authed_request("GET", "/", &cookie))
            .await
            .expect("static root");
        assert_eq!(static_response.status(), StatusCode::OK);
        assert_security_headers(&static_response);
        let html = body_string(static_response).await;
        assert_eq!(html, "<html>INDEX</html>");
        let spa = router
            .clone()
            .oneshot(authed_request("GET", "/deep/link", &cookie))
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
        let state = test_state(dir.clone()).await;
        let session = state
            .sessions
            .create("127.0.0.1".parse().expect("ip"), 43_200, Utc::now())
            .await;
        let cookie = format!("httpx_admin_session={}", session.id);
        let router = build_router(state);
        for uri in ["/api", "/api/does-not-exist", "/api/instances"] {
            let response = router
                .clone()
                .oneshot(request("GET", uri))
                .await
                .expect("api 404");
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "uri={uri}");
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
            assert_eq!(json["error"]["code"], "UNAUTHENTICATED");
            assert!(!body.contains("INDEX-MARKER"));
        }
        let authenticated_unknown = router
            .clone()
            .oneshot(authed_request("GET", "/api/does-not-exist", &cookie))
            .await
            .expect("authenticated unknown api");
        assert_eq!(authenticated_unknown.status(), StatusCode::NOT_FOUND);
        let body = body_string(authenticated_unknown).await;
        assert!(body.contains("NOT_FOUND"));
        assert!(!body.contains("INDEX-MARKER"));
        let missing_rsc = router
            .clone()
            .oneshot(authed_request("GET", "/__next.AB.MISSING.txt", &cookie))
            .await
            .expect("rsc 404");
        assert_eq!(missing_rsc.status(), StatusCode::NOT_FOUND);
        assert_security_headers(&missing_rsc);
        assert!(!body_string(missing_rsc).await.contains("INDEX-MARKER"));

        let traversal = router
            .clone()
            .oneshot(authed_request("GET", "/%2e%2e/secret.txt", &cookie))
            .await
            .expect("traversal");
        assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
        assert_security_headers(&traversal);

        let post_static = router
            .clone()
            .oneshot(authed_request("POST", "/", &cookie))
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

    #[tokio::test]
    async fn logs_instance_id_is_normalized_and_protected_405_runs_after_auth_and_csrf() {
        let dir = temp_dir("f04");
        fs::write(dir.join("index.html"), "<html>INDEX</html>").expect("index");
        let state = test_state(dir.clone()).await;
        let upper = "00000000-0000-4000-8000-00000000ABCD";
        let canonical = upper.to_lowercase();
        state.logs.append(crate::logging::LogRecord::now(
            crate::logging::LogLevel::Info,
            "test",
            "needle",
            Some(canonical.clone()),
            None,
            None,
        ));
        let session = state
            .sessions
            .create("127.0.0.1".parse().expect("ip"), 43_200, Utc::now())
            .await;
        let cookie = format!("httpx_admin_session={}", session.id);
        let router = build_router(state);
        let get = |uri: String, cookie: Option<String>| {
            let mut builder = HttpRequest::builder().method("GET").uri(uri);
            if let Some(cookie) = cookie {
                builder = builder.header(COOKIE.as_str(), cookie);
            }
            builder.body(Body::empty()).expect("request")
        };
        for query in ["instanceId=", "instanceId=%20%20", "instanceId=not-a-uuid"] {
            let response = router
                .clone()
                .oneshot(get(format!("/api/logs?{query}"), Some(cookie.clone())))
                .await
                .expect("logs invalid");
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{query}"
            );
            let body: serde_json::Value =
                serde_json::from_str(&body_string(response).await).expect("json");
            assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
            assert!(body["error"]["details"]
                .as_array()
                .expect("details")
                .iter()
                .any(|detail| detail["field"] == "instanceId"));
        }
        let response = router
            .clone()
            .oneshot(get(
                format!("/api/logs?instanceId=%20%20{upper}%20%20"),
                Some(cookie.clone()),
            ))
            .await
            .expect("logs normalized");
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value =
            serde_json::from_str(&body_string(response).await).expect("json");
        let items = body["items"].as_array().expect("items");
        assert_eq!(
            items.len(),
            1,
            "uppercase/whitespace UUID must normalize to lowercase"
        );
        assert_eq!(items[0]["message"], "needle");
        assert_eq!(items[0]["instanceId"], canonical);

        // Unauthenticated unsupported protected methods -> 401 JSON.
        for (method, uri) in [
            ("DELETE", "/api/config"),
            ("GET", "/api/auth/logout"),
            ("PUT", "/api/bans"),
        ] {
            let response = router
                .clone()
                .oneshot(
                    HttpRequest::builder()
                        .method(method)
                        .uri(uri)
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("unauth");
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {uri}"
            );
            assert!(
                response.headers().get("allow").is_none(),
                "401 must not leak Allow for {method} {uri}"
            );
            let body: serde_json::Value =
                serde_json::from_str(&body_string(response).await).expect("json");
            assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
        }
        // Valid session but missing CSRF on unsupported unsafe method -> 403 (before 405).
        let response = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("DELETE")
                    .uri("/api/config")
                    .header(COOKIE.as_str(), &cookie)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("no csrf");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(
            response.headers().get("allow").is_none(),
            "403 must not leak Allow"
        );
        let body: serde_json::Value =
            serde_json::from_str(&body_string(response).await).expect("json");
        assert_eq!(body["error"]["code"], "CSRF_INVALID");
        // Valid session + CSRF -> 405 JSON with Allow.
        let response = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("DELETE")
                    .uri("/api/config")
                    .header(COOKIE.as_str(), &cookie)
                    .header("X-CSRF-Token", &session.csrf_token)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("405");
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get("allow")
                .and_then(|v| v.to_str().ok()),
            Some("GET,HEAD,PATCH")
        );
        let body: serde_json::Value =
            serde_json::from_str(&body_string(response).await).expect("json");
        assert_eq!(body["error"]["code"], "METHOD_NOT_ALLOWED");
        // Valid session GET logout (safe, no CSRF) -> 405 Allow POST.
        let response = router
            .clone()
            .oneshot(get("/api/auth/logout".to_owned(), Some(cookie.clone())))
            .await
            .expect("logout GET");
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get("allow")
                .and_then(|v| v.to_str().ok()),
            Some("POST")
        );
        // Public wrong method stays public 405 JSON.
        let response = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/health")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("public 405");
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get("allow")
                .and_then(|v| v.to_str().ok()),
            Some("GET,HEAD")
        );
        let body: serde_json::Value =
            serde_json::from_str(&body_string(response).await).expect("json");
        assert_eq!(body["error"]["code"], "METHOD_NOT_ALLOWED");
        let _ = fs::remove_dir_all(&dir);
    }
}
