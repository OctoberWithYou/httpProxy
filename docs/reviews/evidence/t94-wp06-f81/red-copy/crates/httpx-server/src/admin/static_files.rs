//! 管理台静态资源托管（`docs/architecture.md` §6.2 + Next RSC 点分路径约定）。
//!
//! 规则：仅 `GET`/`HEAD`；percent-decode 后拒绝 NUL、反斜杠、冒号、`..` 段与非法编码（400）；真实文件
//! 优先 → 目录 `index.html` → Next RSC `__next.<seg>.<rest>.txt` 点分路径映射（剥 `.txt` 后把其余 `.`
//! 换成 `/`，查 `<prefix>/__next.<seg>/<...>.txt`；目录名泛化不写死）→ `path.html` → 根 `index.html`
//! SPA 回退。任何 `*__next.*` 请求真实文件/映射均缺失时直接 404（绝不回退 index.html）；静态目录缺失或
//! 未构建时 404 纯文本且不暴露绝对路径。所有文件读取前经 canonicalize + `starts_with(root_canonical)`
//! 校验，防止目录穿越/符号链接逃逸。MIME/缓存：`.js`→`text/javascript; charset=utf-8`、`.css`→
//! `text/css; charset=utf-8`、`.html`→`text/html; charset=utf-8`、`.json`→`application/json`、`.svg`→
//! `image/svg+xml`、`.ico`→`image/x-icon`、`.txt`→`text/plain; charset=utf-8`，其它由 `mime_guess`
//! 或 `application/octet-stream`；`/assets/*` 与 `/_next/static/*` 为 `public, max-age=31536000, immutable`；
//! `index.html`/SPA 回退/`path.html` 回退为 `no-cache`。

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::header::{ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;

/// 静态文件解析结果（handler 据其读取文件并组装响应）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticResolution {
    /// 经 canonicalize 且在静态根内的实际文件路径。
    pub path: PathBuf,
    /// 完整 `Content-Type`。
    pub content_type: String,
    /// 可选 `Cache-Control`。
    pub cache_control: Option<&'static str>,
    /// 是否 SPA/HTML 回退（index.html、path.html、目录 index.html 或根回退）。
    pub is_spa_fallback: bool,
}

/// 静态请求失败（纯文本响应，不含绝对路径）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticFailure {
    /// HTTP 状态码（400/404/405/500）。
    pub status: StatusCode,
    /// 可安全返回给客户端的纯文本消息。
    pub message: String,
}

impl StaticFailure {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

/// 管理台静态目录处理器（轻量克隆）。
#[derive(Clone, Debug)]
pub struct StaticFiles {
    root: PathBuf,
}

const NOT_BUILT_MESSAGE: &str = "管理台静态资源未构建：请将 Next.js 导出产物放到 staticDir";

impl StaticFiles {
    /// 以 staticDir 构造（可为相对/绝对路径；不存在不阻止构造，请求返回 404）。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 配置的 staticDir（原始值）。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 解析静态请求：只做路径校验与文件系统存在性判断（不读文件内容）。
    pub fn resolve(
        &self,
        method: &Method,
        raw_path: &str,
    ) -> Result<StaticResolution, StaticFailure> {
        if method != Method::GET && method != Method::HEAD {
            return Err(StaticFailure::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "Method Not Allowed",
            ));
        }
        let decoded = percent_decode(raw_path)?;
        if decoded.contains('\0') || decoded.contains('\\') {
            return Err(StaticFailure::new(
                StatusCode::BAD_REQUEST,
                "非法静态资源路径",
            ));
        }
        let mut components: Vec<String> = Vec::new();
        for segment in decoded.split('/') {
            if segment.is_empty() || segment == "." {
                continue;
            }
            if segment == ".." || segment.contains(':') {
                return Err(StaticFailure::new(
                    StatusCode::BAD_REQUEST,
                    "非法静态资源路径",
                ));
            }
            components.push(segment.to_owned());
        }
        let Ok(root_canonical) = std::fs::canonicalize(&self.root) else {
            return Err(StaticFailure::new(StatusCode::NOT_FOUND, NOT_BUILT_MESSAGE));
        };
        if !root_canonical.is_dir() {
            return Err(StaticFailure::new(StatusCode::NOT_FOUND, NOT_BUILT_MESSAGE));
        }
        let checked = |relative: &[String]| -> Option<PathBuf> {
            let mut candidate = root_canonical.clone();
            for part in relative {
                candidate.push(part);
            }
            let canonical = std::fs::canonicalize(&candidate).ok()?;
            if canonical.starts_with(&root_canonical) {
                Some(canonical)
            } else {
                None
            }
        };

        // 1) 真实文件优先（含 point-dotted 的 Next 载荷若直接存在）。
        if let Some(path) = checked(&components) {
            if path.is_file() {
                return Ok(self.resolution(
                    path,
                    &components,
                    components.last().is_some_and(|name| name == "index.html"),
                    false,
                ));
            }
            if path.is_dir() {
                let mut directory_index = components.clone();
                directory_index.push("index.html".to_owned());
                if let Some(index_path) =
                    checked(&directory_index).filter(|candidate| candidate.is_file())
                {
                    return Ok(self.resolution(index_path, &directory_index, true, true));
                }
            }
        }

        // 2) Next RSC 点分路径（均失败直接 404，不进入 SPA 回退）。
        let requests_next = components.iter().any(|part| part.starts_with("__next."));
        if requests_next {
            if let Some(mapped) = map_next_rsc_components(&components) {
                if let Some(path) = checked(&mapped).filter(|candidate| candidate.is_file()) {
                    return Ok(self.resolution(path, &mapped, false, false));
                }
            }
            return Err(StaticFailure::new(StatusCode::NOT_FOUND, "静态资源不存在"));
        }

        // 3) 普通路由：path.html 回退。
        if let Some(last) = components.last() {
            let mut html_route = components.clone();
            html_route.pop();
            html_route.push(format!("{last}.html"));
            if let Some(path) = checked(&html_route).filter(|candidate| candidate.is_file()) {
                return Ok(self.resolution(path, &html_route, true, true));
            }
        }
        // 4) 根 index.html SPA 回退。
        let root_index = vec!["index.html".to_owned()];
        if let Some(path) = checked(&root_index).filter(|candidate| candidate.is_file()) {
            return Ok(self.resolution(path, &root_index, true, true));
        }
        Err(StaticFailure::new(StatusCode::NOT_FOUND, NOT_BUILT_MESSAGE))
    }

    fn resolution(
        &self,
        path: PathBuf,
        relative: &[String],
        no_cache: bool,
        is_spa_fallback: bool,
    ) -> StaticResolution {
        let content_type = content_type_for(&path);
        let immutable = relative.first().is_some_and(|first| first == "assets")
            || (relative.first().is_some_and(|first| first == "_next")
                && relative.get(1).is_some_and(|second| second == "static"));
        let cache_control = if immutable {
            Some("public, max-age=31536000, immutable")
        } else if no_cache {
            Some("no-cache")
        } else {
            None
        };
        StaticResolution {
            path,
            content_type,
            cache_control,
            is_spa_fallback,
        }
    }

    /// 处理静态请求并返回纯文本/文件响应（由 Router fallback 调用；`raw_path` 为不含 query 的路径）。
    pub async fn serve(&self, method: &Method, raw_path: &str) -> Response {
        if method != Method::GET && method != Method::HEAD {
            return text_response(
                StatusCode::METHOD_NOT_ALLOWED,
                "Method Not Allowed\n",
                Some((ALLOW.as_str(), "GET, HEAD")),
            );
        }
        let resolution = match self.resolve(method, raw_path) {
            Ok(resolution) => resolution,
            Err(failure) => {
                return text_response(failure.status, &format!("{}\n", failure.message), None)
            }
        };
        match tokio::fs::read(&resolution.path).await {
            Ok(bytes) => {
                let length = bytes.len().to_string();
                let mut builder = Response::builder()
                    .status(StatusCode::OK)
                    .header(CONTENT_TYPE, resolution.content_type.as_str())
                    .header(CONTENT_LENGTH, length);
                if let Some(cache_control) = resolution.cache_control {
                    builder = builder.header(CACHE_CONTROL, cache_control);
                }
                let body = if method == Method::HEAD {
                    Body::empty()
                } else {
                    Body::from(bytes)
                };
                match builder.body(body) {
                    Ok(response) => response,
                    Err(_) => text_response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "读取静态资源失败\n",
                        None,
                    ),
                }
            }
            Err(error) => {
                // 响应不暴露绝对路径/内部细节；仅 stderr 诊断。
                eprintln!("httpx-server: 读取静态资源失败: {error}");
                text_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "读取静态资源失败\n",
                    None,
                )
            }
        }
    }
}

fn text_response(
    status: StatusCode,
    message: &str,
    extra_header: Option<(&str, &str)>,
) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(CONTENT_LENGTH, message.len().to_string());
    if let Some((name, value)) = extra_header {
        builder = builder.header(name, value);
    }
    match builder.body(Body::from(message.to_owned())) {
        Ok(response) => response,
        Err(_) => Response::new(Body::empty()),
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(raw: &str) -> Result<String, StaticFailure> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value);
            let low = bytes.get(index + 2).copied().and_then(hex_value);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(StaticFailure::new(StatusCode::BAD_REQUEST, "非法 URL 编码"));
            };
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded)
        .map_err(|_| StaticFailure::new(StatusCode::BAD_REQUEST, "非法静态资源路径"))
}

/// 把 Next RSC 请求路径 `.../__next.<seg>.<rest>.txt` 映射为嵌套文件组件
/// `.../__next.<seg>/<rest 中点换斜杠>.txt`；不匹配或含空段/`..` 返回 `None`（调用方按 404 处理）。
fn map_next_rsc_components(components: &[String]) -> Option<Vec<String>> {
    let last = components.last()?;
    let inner = last.strip_prefix("__next.")?.strip_suffix(".txt")?;
    let (segment, rest) = inner.split_once('.')?;
    if segment.is_empty() || rest.is_empty() {
        return None;
    }
    let mapped_rest = rest.replace('.', "/");
    let parts: Vec<&str> = mapped_rest.split('/').collect();
    if parts.is_empty()
        || parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return None;
    }
    let mut mapped: Vec<String> = components[..components.len() - 1].to_vec();
    mapped.push(format!("__next.{segment}"));
    for part in &parts[..parts.len() - 1] {
        mapped.push((*part).to_owned());
    }
    mapped.push(format!("{}.txt", parts[parts.len() - 1]));
    Some(mapped)
}

fn content_type_for(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8".to_owned(),
        Some("css") => "text/css; charset=utf-8".to_owned(),
        Some("html") | Some("htm") => "text/html; charset=utf-8".to_owned(),
        Some("json") => "application/json".to_owned(),
        Some("svg") => "image/svg+xml".to_owned(),
        Some("ico") => "image/x-icon".to_owned(),
        Some("txt") => "text/plain; charset=utf-8".to_owned(),
        _ => mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_static_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-static-{label}-{nanos}-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp static root");
        dir
    }

    fn write(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(&path, bytes).expect("write static fixture");
        path
    }

    #[test]
    fn real_files_mime_cache_and_head_spa_fallbacks() {
        let root = temp_static_dir("basic");
        write(&root, "index.html", b"<html>INDEX-MARKER</html>");
        write(&root, "instances.html", b"<html>INSTANCES-PAGE</html>");
        write(&root, "assets/app.js", b"console.log('js')");
        write(&root, "assets/style.css", b"body{}");
        write(&root, "data.json", b"{\"ok\":true}");
        write(&root, "logo.svg", b"<svg/>");
        write(&root, "favicon.ico", b"ico");
        write(&root, "font.woff2", b"woff2");
        write(&root, "blob.bin", b"binary");
        write(&root, "docs/index.html", b"<html>DOCS-INDEX</html>");
        write(&root, "_next/static/chunks/chunk.js", b"chunk");
        let files = StaticFiles::new(&root);
        let get = Method::GET;

        let index = files.resolve(&get, "/").expect("root index");
        assert!(index.path.ends_with("index.html"));
        assert_eq!(index.content_type, "text/html; charset=utf-8");
        assert_eq!(index.cache_control, Some("no-cache"));
        assert!(index.is_spa_fallback);

        let js = files.resolve(&get, "/assets/app.js").expect("js");
        assert_eq!(js.content_type, "text/javascript; charset=utf-8");
        assert_eq!(
            js.cache_control,
            Some("public, max-age=31536000, immutable")
        );
        let immutable_next = files
            .resolve(&get, "/_next/static/chunks/chunk.js")
            .expect("next static");
        assert_eq!(
            immutable_next.content_type,
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            immutable_next.cache_control,
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(
            files
                .resolve(&get, "/assets/style.css")
                .expect("css")
                .content_type,
            "text/css; charset=utf-8"
        );
        assert_eq!(
            files
                .resolve(&get, "/data.json")
                .expect("json")
                .content_type,
            "application/json"
        );
        assert_eq!(
            files.resolve(&get, "/logo.svg").expect("svg").content_type,
            "image/svg+xml"
        );
        assert_eq!(
            files
                .resolve(&get, "/favicon.ico")
                .expect("ico")
                .content_type,
            "image/x-icon"
        );
        assert_eq!(
            files
                .resolve(&get, "/font.woff2")
                .expect("woff2")
                .content_type,
            "font/woff2"
        );
        assert_eq!(
            files.resolve(&get, "/blob.bin").expect("bin").content_type,
            "application/octet-stream"
        );
        assert_eq!(
            files
                .resolve(&get, "/assets/app.js")
                .expect("js")
                .cache_control,
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(
            files
                .resolve(&get, "/data.json")
                .expect("json")
                .cache_control,
            None
        );

        let docs = files.resolve(&get, "/docs/").expect("directory index");
        assert!(docs.path.ends_with("docs/index.html"));
        assert_eq!(docs.content_type, "text/html; charset=utf-8");
        assert_eq!(docs.cache_control, Some("no-cache"));
        assert!(docs.is_spa_fallback);

        let path_html = files
            .resolve(&get, "/instances")
            .expect("path.html fallback");
        assert!(path_html.path.ends_with("instances.html"));
        assert_eq!(path_html.cache_control, Some("no-cache"));
        let spa = files
            .resolve(&get, "/deep/link/route")
            .expect("spa fallback");
        assert!(spa.path.ends_with("index.html"));
        assert_eq!(spa.cache_control, Some("no-cache"));
        assert!(spa.is_spa_fallback);
        let head = files
            .resolve(&Method::HEAD, "/instances")
            .expect("HEAD resolves");
        assert!(head.path.ends_with("instances.html"));
        assert_eq!(
            files
                .resolve(&Method::POST, "/")
                .expect_err("POST rejected")
                .status,
            StatusCode::METHOD_NOT_ALLOWED
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn next_rsc_dotted_payload_maps_to_nested_files_generically_and_missing_is_404_not_index() {
        let root = temp_static_dir("rsc");
        write(&root, "index.html", b"INDEX_FALLBACK_SENTINEL");
        write(&root, "__next.!KGFwcCk/__PAGE__.txt", b"PAYLOAD-ROOT");
        write(
            &root,
            "instances/__next.!KGFwcCk/instances/__PAGE__.txt",
            b"PAYLOAD-INSTANCES",
        );
        write(&root, "instances/__next._tree.txt", b"DIRECT-TREE");
        write(
            &root,
            "other/__next.BUILD_XYZ/__PAGE__.txt",
            b"PAYLOAD-OTHER",
        );
        let files = StaticFiles::new(&root);
        let get = Method::GET;

        let root_payload = files
            .resolve(&get, "/__next.!KGFwcCk.__PAGE__.txt")
            .expect("root RSC mapping");
        assert!(
            root_payload.path.ends_with("__next.!KGFwcCk/__PAGE__.txt"),
            "{:?}",
            root_payload.path
        );
        assert_eq!(root_payload.content_type, "text/plain; charset=utf-8");
        assert!(!root_payload.is_spa_fallback);

        let nested = files
            .resolve(&get, "/instances/__next.!KGFwcCk.instances.__PAGE__.txt")
            .expect("nested RSC mapping");
        assert!(
            nested
                .path
                .ends_with("instances/__next.!KGFwcCk/instances/__PAGE__.txt"),
            "{:?}",
            nested.path
        );
        let other_build = files
            .resolve(&get, "/other/__next.BUILD_XYZ.__PAGE__.txt")
            .expect("generic build segment");
        assert!(other_build
            .path
            .ends_with("other/__next.BUILD_XYZ/__PAGE__.txt"));
        let direct = files
            .resolve(&get, "/instances/__next._tree.txt")
            .expect("direct real __next file wins");
        assert!(direct.path.ends_with("instances/__next._tree.txt"));
        assert_eq!(direct.content_type, "text/plain; charset=utf-8");

        for missing in [
            "/__next.!KGFwcCk.MISSING.txt",
            "/__next.!KGFwcCk.MISSING.PAGE.txt",
            "/instances/__next.!KGFwcCk.instances.NO_SUCH.txt",
            "/__next.!KGFwcCk.__PAGE__",
            "/other/__next.BUILD_XYZ.nope.txt",
        ] {
            let failure = files
                .resolve(&get, missing)
                .expect_err("missing __next payload must 404");
            assert_eq!(failure.status, StatusCode::NOT_FOUND, "path={missing}");
            assert!(!failure.message.contains("INDEX_FALLBACK_SENTINEL"));
            assert!(
                !failure.message.contains(root.to_string_lossy().as_ref()),
                "must not leak absolute path"
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn traversal_and_encoded_escape_are_rejected_and_missing_static_dir_is_404() {
        let parent = temp_static_dir("traversal-parent");
        let root = parent.join("out");
        fs::create_dir_all(&root).expect("create root");
        fs::write(parent.join("secret.txt"), b"TOP-SECRET-OUTSIDE").expect("secret outside root");
        fs::write(root.join("index.html"), b"INDEX").expect("index");
        fs::write(root.join("ok.txt"), b"OK").expect("ok");
        let files = StaticFiles::new(&root);
        let get = Method::GET;
        assert!(files.resolve(&get, "/ok.txt").is_ok());
        for bad in [
            "/../secret.txt",
            "/assets/../secret.txt",
            "/%2e%2e/secret.txt",
            "/%2e%2e%2fsecret.txt",
            "/..%5csecret.txt",
            "/ok.txt%00.html",
            "/bad%ZZpath",
            "/a%2f..%2f..%2fsecret.txt",
            "/C:secret.txt",
        ] {
            let failure = files
                .resolve(&get, bad)
                .expect_err("unsafe path must be rejected");
            assert_eq!(failure.status, StatusCode::BAD_REQUEST, "path={bad}");
            assert!(!failure.message.contains("TOP-SECRET-OUTSIDE"));
        }

        let missing = StaticFiles::new(parent.join("does-not-exist"));
        let failure = missing
            .resolve(&get, "/anything")
            .expect_err("missing static dir -> 404");
        assert_eq!(failure.status, StatusCode::NOT_FOUND);
        assert!(failure.message.contains("静态资源未构建"));
        assert!(
            !failure.message.contains("does-not-exist"),
            "no absolute path leak"
        );
        let empty = temp_static_dir("empty");
        let failure = StaticFiles::new(&empty)
            .resolve(&get, "/anything")
            .expect_err("empty static dir -> 404");
        assert_eq!(failure.status, StatusCode::NOT_FOUND);
        let _ = fs::remove_dir_all(&parent);
        let _ = fs::remove_dir_all(&empty);
    }

    #[tokio::test]
    async fn serve_returns_bodies_headers_head_and_error_responses() {
        let root = temp_static_dir("serve");
        write(&root, "index.html", b"<html>SPA-BODY</html>");
        write(&root, "assets/app.js", b"console.log('served')");
        let files = StaticFiles::new(&root);
        let response = files.serve(&Method::GET, "/assets/app.js").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=31536000, immutable")
        );
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body")
            .to_vec();
        assert_eq!(body, b"console.log('served')");

        let head = files.serve(&Method::HEAD, "/index.html").await;
        assert_eq!(head.status(), StatusCode::OK);
        assert!(head.headers().contains_key(CONTENT_LENGTH));
        let head_body = axum::body::to_bytes(head.into_body(), 1024 * 1024)
            .await
            .expect("head body");
        assert!(head_body.is_empty());

        let spa = files.serve(&Method::GET, "/some/deep/link").await;
        assert_eq!(spa.status(), StatusCode::OK);
        assert_eq!(
            spa.headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
        let spa_body = axum::body::to_bytes(spa.into_body(), 1024 * 1024)
            .await
            .expect("spa body")
            .to_vec();
        assert_eq!(spa_body, b"<html>SPA-BODY</html>");

        let post = files.serve(&Method::POST, "/").await;
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            post.headers().get(ALLOW).and_then(|v| v.to_str().ok()),
            Some("GET, HEAD")
        );

        let missing_rsc = files.serve(&Method::GET, "/__next.AB.MISSING.txt").await;
        assert_eq!(missing_rsc.status(), StatusCode::NOT_FOUND);
        let missing_body = axum::body::to_bytes(missing_rsc.into_body(), 1024 * 1024)
            .await
            .expect("missing body");
        assert!(!String::from_utf8_lossy(&missing_body).contains("SPA-BODY"));
        let _ = fs::remove_dir_all(&root);
    }
}
