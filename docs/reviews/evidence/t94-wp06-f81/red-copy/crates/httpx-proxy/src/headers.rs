//! 代理数据面的头策略（architecture §9.2 / api-contract §5.3）。
//!
//! - 固定的 hop-by-hop/受限头集合（名称大小写不敏感）；
//! - `Connection` 头中逐项列出的头名（逗号分隔、trim、大小写不敏感）；
//! - HTTP/2 伪头（`:` 开头；`http::HeaderMap` 的合法 `HeaderName` 不允许冒号，仍做防御性检查）；
//! - 其余头按原值/同名多值原样保留（除 Host/Content-Length 由上层重建）。
//!
//! SSE 判定只看目标响应的 `Content-Type` 任一值：bytes 经 lossy UTF-8 + ASCII 小写后包含
//! `text/event-stream`；target `Host` authority 复用 `httpx-types` 的默认端口省略/IPv6 方括号规则。

use http::header::{CONNECTION, CONTENT_TYPE};
use http::{HeaderMap, Method};
use httpx_types::TargetSpec;

/// 数据面允许的 7 个方法（区分大小写；其余含 CONNECT/TRACE/小写 get → 405）。
pub const ALLOWED_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// 405 响应的 `Allow` 头值（api-contract §5.2 指定顺序）。
pub const ALLOW_HEADER_VALUE: &str = "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS";

/// 请求转发前固定移除的头（lowercase；另有 `Connection` 逐项与伪头）。
const REQUEST_FIXED_REMOVE: [&str; 11] = [
    "connection",
    "content-length",
    "expect",
    "host",
    "upgrade",
    "transfer-encoding",
    "proxy-authorization",
    "proxy-connection",
    "keep-alive",
    "te",
    "trailer",
];

/// 响应下发前固定移除的头（lowercase；`content-length` 由服务层按 HEAD/204/304/普通体决定；
/// `connection` 逐项列出的头另行移除）。
const RESPONSE_FIXED_REMOVE: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// 判断方法是否在数据面白名单内（`GET/HEAD/POST/PUT/PATCH/DELETE/OPTIONS`，大小写敏感）。
pub fn is_allowed_method(method: &Method) -> bool {
    ALLOWED_METHODS.contains(&method.as_str())
}

/// 收集所有 `Connection` 头值中的逐项头名（逗号分隔、trim、ASCII 小写、去空）。
fn connection_tokens(headers: &HeaderMap) -> Vec<String> {
    let mut tokens = Vec::new();
    for value in headers.get_all(CONNECTION).iter() {
        let text = String::from_utf8_lossy(value.as_bytes());
        for token in text.split(',') {
            let token = token.trim();
            if !token.is_empty() {
                tokens.push(token.to_ascii_lowercase());
            }
        }
    }
    tokens
}

/// 通用过滤：移除固定集合中的头、`Connection` 逐项列出的头以及以 `:` 开头的伪头；其余保留
/// 原名称/原值字节与同名多值顺序（`HeaderMap::iter` 按名内值顺序输出，`append` 保持）。
fn filter(headers: &HeaderMap, fixed_remove: &[&str]) -> HeaderMap {
    let tokens = connection_tokens(headers);
    let mut filtered = HeaderMap::new();
    for (name, value) in headers.iter() {
        let lower = name.as_str();
        if lower.starts_with(':')
            || fixed_remove.contains(&lower)
            || tokens.iter().any(|token| token == lower)
        {
            continue;
        }
        filtered.append(name.clone(), value.clone());
    }
    filtered
}

/// 过滤发往目标的请求头（api-contract §5.3 请求规则）。
///
/// 移除：`connection, content-length, expect, host, upgrade, transfer-encoding,
/// proxy-authorization, proxy-connection, keep-alive, te, trailer`、`Connection` 头中逐项列出的
/// 头名、伪头。保留其余头（含 `Authorization`、`Cookie`、`Accept-Encoding`、`Content-Type`、
/// 多值自定义头与 `X-Forwarded-*` 原样透传）。`Host` 由隧道客户端按目标 authority 重写；
/// `Content-Length` 由上游 HTTP 栈按实际转发体长度设置。
pub fn filter_request_headers(headers: &HeaderMap) -> HeaderMap {
    filter(headers, &REQUEST_FIXED_REMOVE)
}

/// 过滤下发给下游的响应头（api-contract §5.3 响应规则）。
///
/// 移除：`connection, keep-alive, proxy-authenticate, proxy-authorization, te, trailer,
/// transfer-encoding, upgrade`、`Connection` 头中逐项列出的头名与伪头。**保留** `Content-Length`
/// （服务层决定：HEAD/204/304 保留目标值；普通 buffered 响应删除后由 hyper 按体长重建；SSE 删除
/// 并使用 chunked）以及 `Content-Encoding`、`Set-Cookie` 多值等其余头原样。
pub fn filter_response_headers(headers: &HeaderMap) -> HeaderMap {
    filter(headers, &RESPONSE_FIXED_REMOVE)
}

/// 目标响应是否为 SSE：任一 `Content-Type` 值大小写不敏感包含 `text/event-stream`。
///
/// 与 `httpx-tunnel::forward` 的判定保持一致（目标侧已决定走 `SSE_*` 帧；本函数用于断言/测试与
/// 上层诊断，不二次决定隧道模式）。
pub fn is_sse_content_type(headers: &HeaderMap) -> bool {
    headers.get_all(CONTENT_TYPE).iter().any(|value| {
        String::from_utf8_lossy(value.as_bytes())
            .to_ascii_lowercase()
            .contains("text/event-stream")
    })
}

/// 目标 authority（`Host` 头/上游请求的权威值）：默认端口省略、IPv6 加方括号、主机名小写。
///
/// 直接复用 `TargetSpec::authority`（`httpx-types`），确保与隧道客户端忽略下游 `Host` 后的值
/// 完全一致；下游 `Host`/绝对 URI authority/`X-Forwarded-Host` 均不影响目标。
pub fn target_host_authority(target: &TargetSpec) -> String {
    target.authority()
}

/// 无查询串的原始路径：取第一个 `?` 之前的内容；空路径归一为 `/`（用于访问日志/RequestMeta）。
pub fn path_without_query(raw_target: &str) -> &str {
    let path = raw_target
        .split_once('?')
        .map_or(raw_target, |(before, _)| before);
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::header::{AUTHORIZATION, CONTENT_LENGTH, HOST, SET_COOKIE, TE, UPGRADE};
    use http::HeaderValue;
    use httpx_types::TargetScheme;

    fn header_map(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                http::HeaderName::from_bytes(name.as_bytes()).expect("test header name"),
                HeaderValue::from_str(value).expect("test header value"),
            );
        }
        map
    }

    #[test]
    fn request_filter_removes_fixed_connection_tokens_and_keeps_multivalue() {
        let headers = header_map(&[
            ("Host", "evil.example"),
            ("Connection", "X-Hop, keep-alive"),
            ("X-Hop", "drop"),
            ("Proxy-Connection", "keep-alive"),
            ("Keep-Alive", "timeout=5"),
            ("Upgrade", "websocket"),
            ("TE", "trailers"),
            ("Trailer", "X-Trailer"),
            ("Proxy-Authorization", "Basic secret"),
            ("Expect", "100-continue"),
            ("Content-Length", "3"),
            ("Transfer-Encoding", "chunked"),
            ("X-Custom", "a"),
            ("X-Multi", "1"),
            ("X-Multi", "2"),
            ("Authorization", "Bearer t"),
            ("X-Forwarded-Host", "evil.example"),
            ("Accept-Encoding", "gzip"),
            ("X-Hop-Other", "keep"),
        ]);
        let filtered = filter_request_headers(&headers);
        for gone in [
            "host",
            "connection",
            "x-hop",
            "proxy-connection",
            "keep-alive",
            "upgrade",
            "te",
            "trailer",
            "proxy-authorization",
            "expect",
            "content-length",
            "transfer-encoding",
        ] {
            assert!(!filtered.contains_key(gone), "{gone} must be stripped");
        }
        assert_eq!(
            filtered.get("x-custom").and_then(|v| v.to_str().ok()),
            Some("a")
        );
        let multi: Vec<&str> = filtered
            .get_all("x-multi")
            .iter()
            .map(|v| v.to_str().expect("ascii"))
            .collect();
        assert_eq!(multi, vec!["1", "2"]);
        assert_eq!(
            filtered
                .get(AUTHORIZATION.as_str())
                .and_then(|v| v.to_str().ok()),
            Some("Bearer t")
        );
        assert_eq!(
            filtered
                .get("x-forwarded-host")
                .and_then(|v| v.to_str().ok()),
            Some("evil.example"),
            "caller-supplied X-Forwarded-* passes through untouched"
        );
        assert_eq!(
            filtered
                .get("accept-encoding")
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        assert_eq!(
            filtered.get("x-hop-other").and_then(|v| v.to_str().ok()),
            Some("keep")
        );
        assert!(filtered.get(HOST).is_none());
        assert!(filtered.get(CONTENT_LENGTH).is_none());
        assert!(filtered.get(TE).is_none());
        assert!(filtered.get(UPGRADE).is_none());
    }

    #[test]
    fn response_filter_removes_connection_tokens_and_preserves_set_cookie_and_length() {
        let headers = header_map(&[
            ("Connection", "X-Remove"),
            ("X-Remove", "1"),
            ("Keep-Alive", "timeout=5"),
            ("Upgrade", "h2c"),
            ("Proxy-Authenticate", "Basic"),
            ("Proxy-Authorization", "Basic x"),
            ("Te", "trailers"),
            ("Trailer", "X-T"),
            ("Transfer-Encoding", "chunked"),
            ("Content-Length", "10"),
            ("Content-Encoding", "gzip"),
            ("Content-Type", "text/plain"),
            ("X-Resp", "v"),
            ("Set-Cookie", "a=1"),
            ("Set-Cookie", "b=2"),
            ("X-Remove-Other", "keep"),
        ]);
        let filtered = filter_response_headers(&headers);
        for gone in [
            "connection",
            "x-remove",
            "keep-alive",
            "upgrade",
            "proxy-authenticate",
            "proxy-authorization",
            "te",
            "trailer",
            "transfer-encoding",
        ] {
            assert!(!filtered.contains_key(gone), "{gone} must be stripped");
        }
        assert_eq!(
            filtered.get("content-length").and_then(|v| v.to_str().ok()),
            Some("10"),
            "content-length is decided by service layer"
        );
        assert_eq!(
            filtered
                .get("content-encoding")
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        let cookies: Vec<&str> = filtered
            .get_all(SET_COOKIE)
            .iter()
            .map(|v| v.to_str().expect("ascii"))
            .collect();
        assert_eq!(cookies, vec!["a=1", "b=2"]);
        assert_eq!(
            filtered.get("x-resp").and_then(|v| v.to_str().ok()),
            Some("v")
        );
        assert_eq!(
            filtered.get("x-remove-other").and_then(|v| v.to_str().ok()),
            Some("keep")
        );
    }

    #[test]
    fn sse_detection_is_case_insensitive_contains_on_any_content_type_value() {
        let sse = header_map(&[("Content-Type", "text/event-stream; charset=UTF-8")]);
        assert!(is_sse_content_type(&sse));
        let upper = header_map(&[("Content-Type", "Text/Event-Stream")]);
        assert!(is_sse_content_type(&upper));
        let mixed_multi = header_map(&[
            ("Content-Type", "application/json"),
            ("Content-Type", "application/X-text/event-stream-foo"),
        ]);
        assert!(is_sse_content_type(&mixed_multi));
        let json = header_map(&[("Content-Type", "application/json; charset=utf-8")]);
        assert!(!is_sse_content_type(&json));
        assert!(!is_sse_content_type(&HeaderMap::new()));
    }

    #[test]
    fn methods_are_case_sensitive_and_allow_header_matches_contract() {
        for method in ALLOWED_METHODS {
            assert!(is_allowed_method(
                &Method::from_bytes(method.as_bytes()).expect("method")
            ));
        }
        for rejected in ["CONNECT", "TRACE", "BREW", "get", "PATCH2"] {
            assert!(
                !is_allowed_method(&Method::from_bytes(rejected.as_bytes()).expect("method")),
                "{rejected} must be rejected"
            );
        }
        assert_eq!(
            ALLOW_HEADER_VALUE,
            "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS"
        );
    }

    #[test]
    fn target_authority_matches_default_port_ipv6_rules() {
        let http_default = TargetSpec::new(TargetScheme::Http, "example.com", 80, false);
        assert_eq!(target_host_authority(&http_default), "example.com");
        let http_custom = TargetSpec::new(TargetScheme::Http, "example.com", 8080, false);
        assert_eq!(target_host_authority(&http_custom), "example.com:8080");
        let https_default = TargetSpec::new(TargetScheme::Https, "Example.COM", 443, false);
        assert_eq!(target_host_authority(&https_default), "example.com");
        let v6 = TargetSpec::new(TargetScheme::Http, "::1", 8080, false);
        assert_eq!(target_host_authority(&v6), "[::1]:8080");
        let v6_default = TargetSpec::new(TargetScheme::Https, "::1", 443, false);
        assert_eq!(target_host_authority(&v6_default), "[::1]");
    }

    #[test]
    fn path_without_query_strips_query_and_defaults_empty_to_slash() {
        assert_eq!(path_without_query("/a/b?x=1&y=2"), "/a/b");
        assert_eq!(path_without_query("/a/b?"), "/a/b");
        assert_eq!(path_without_query("/a/%2F..//b"), "/a/%2F..//b");
        assert_eq!(path_without_query("?x=1"), "/");
        assert_eq!(path_without_query(""), "/");
    }
}
