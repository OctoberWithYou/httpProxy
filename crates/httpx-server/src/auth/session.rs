//! 内存会话与 CSRF（architecture §6.3）：`SessionStore` 创建/查询/过期惰性清理/移除/按 IP 移除；
//! 32 字节 CSPRNG hex 会话 ID 与 CSRF token；Cookie 解析/设置/清除；CSRF 常量时间比较。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use tokio::sync::Mutex;

use crate::auth::bans_file::canonical_ip;
use crate::auth::password::constant_time_eq;

/// 管理会话 Cookie 名。
pub const SESSION_COOKIE_NAME: &str = "httpx_admin_session";

/// 一条管理员会话（会话 ID/CSRF 只存内存，不写日志/审计）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// 64 位 hex 会话 ID（32 随机字节）。
    pub id: String,
    /// 64 位 hex CSRF token（与会话绑定，每次登录新生成）。
    pub csrf_token: String,
    /// 管理员用户名（固定 `admin`）。
    pub username: &'static str,
    /// 创建会话时的规范化 TCP 来源 IP。
    pub source_ip: IpAddr,
    /// 创建时刻（UTC）。
    pub created_at: DateTime<Utc>,
    /// 过期时刻（UTC；`now >= expires_at` 即过期）。
    pub expires_at: DateTime<Utc>,
}

/// 管理员会话存储（廉价克隆共享同一内存表；服务重启即清空）。
#[derive(Clone, Default)]
pub struct SessionStore {
    sessions: Arc<Mutex<HashMap<String, Session>>>,
}

fn generate_token_hex() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

impl SessionStore {
    /// 新建空会话存储。
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建新会话：每次生成新的 64 位 hex 会话 ID 与 CSRF token；`expires_at = now + ttl_seconds`。
    pub async fn create(&self, source_ip: IpAddr, ttl_seconds: u32, now: DateTime<Utc>) -> Session {
        let session = Session {
            id: generate_token_hex(),
            csrf_token: generate_token_hex(),
            username: crate::auth::password::ADMIN_USERNAME,
            source_ip: canonical_ip(source_ip),
            created_at: now,
            expires_at: now + Duration::seconds(i64::from(ttl_seconds.max(1))),
        };
        let mut sessions = self.sessions.lock().await;
        sessions.retain(|_, existing| now < existing.expires_at);
        sessions.insert(session.id.clone(), session.clone());
        session
    }

    /// 查询会话：清理全部过期会话；指定 ID 不存在/为空/`now >= expires_at` 返回 `None`。
    pub async fn query(&self, id: &str, now: DateTime<Utc>) -> Option<Session> {
        if id.is_empty() {
            return None;
        }
        let mut sessions = self.sessions.lock().await;
        sessions.retain(|_, existing| now < existing.expires_at);
        sessions.get(id).cloned()
    }

    /// 移除指定会话（登出）；返回被移除的会话（如有）。
    pub async fn remove(&self, id: &str) -> Option<Session> {
        self.sessions.lock().await.remove(id)
    }

    /// 失效某来源 IP 的全部会话（触发封禁时调用；来源 IP 规范化匹配）。
    pub async fn remove_by_ip(&self, ip: IpAddr) {
        let target = canonical_ip(ip);
        self.sessions
            .lock()
            .await
            .retain(|_, session| session.source_ip != target);
    }

    /// 主动清理过期会话；返回移除数量。
    pub async fn purge_expired(&self, now: DateTime<Utc>) -> usize {
        let mut sessions = self.sessions.lock().await;
        let before = sessions.len();
        sessions.retain(|_, existing| now < existing.expires_at);
        before - sessions.len()
    }

    /// 当前内存会话数量（含尚未惰性清理的过期项；测试用）。
    pub async fn len(&self) -> usize {
        self.sessions.lock().await.len()
    }

    /// 当前内存会话是否为空。
    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }
}

/// 从 `Cookie` 头解析指定 Cookie 值：按 `;` 分割、trim、`name=value` 精确匹配 name；空值返回 None。
pub fn parse_cookie(header: &str, name: &str) -> Option<String> {
    for pair in header.split(';') {
        let trimmed = pair.trim();
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        if key.trim() == name {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// 从 `Cookie` 头解析管理会话 ID。
pub fn parse_session_cookie(header: &str) -> Option<String> {
    parse_cookie(header, SESSION_COOKIE_NAME)
}

/// 登录成功 `Set-Cookie` 值：`httpx_admin_session=<id>; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<ttl>`。
pub fn session_cookie_header(session_id: &str, ttl_seconds: u32) -> String {
    format!(
        "{SESSION_COOKIE_NAME}={session_id}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={ttl_seconds}"
    )
}

/// 登出/清除 Cookie 的 `Set-Cookie` 值（空值 + `Max-Age=0`）。
pub fn clear_session_cookie_header() -> String {
    format!("{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0")
}

/// 常量时间 CSRF 比较：期望值与提供值（缺失/空/长度不等/不等均 false）。
pub fn verify_csrf_token(expected: &str, provided: Option<&str>) -> bool {
    let Some(provided) = provided else {
        return false;
    };
    if expected.is_empty() || provided.is_empty() {
        return false;
    }
    constant_time_eq(expected.as_bytes(), provided.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("ip address")
    }

    #[test]
    fn token_hex_is_64_lowercase_hex_chars_and_fresh_each_call() {
        let first = generate_token_hex();
        let second = generate_token_hex();
        assert_eq!(first.len(), 64);
        assert!(first
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
        assert_ne!(first, second);
    }

    #[tokio::test]
    async fn session_create_query_expiry_remove_and_remove_by_ip() {
        let store = SessionStore::new();
        let now = Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .single()
            .expect("timestamp");
        let first = store.create(ip("127.0.0.1"), 10, now).await;
        let second = store.create(ip("127.0.0.1"), 10, now).await;
        assert_eq!(first.id.len(), 64);
        assert_eq!(first.csrf_token.len(), 64);
        assert_ne!(first.id, second.id);
        assert_ne!(first.csrf_token, second.csrf_token);
        assert_eq!(first.username, "admin");
        assert_eq!(first.expires_at, now + Duration::seconds(10));
        assert_eq!(store.query(&first.id, now).await, Some(first.clone()));

        // now >= expires_at 即过期：查询返回 None 并顺手清理。
        assert!(store
            .query(&first.id, now + Duration::seconds(10))
            .await
            .is_none());
        assert_eq!(store.len().await, 0);

        let third = store.create(ip("127.0.0.1"), 30, now).await;
        let fourth = store.create(ip("127.0.0.2"), 30, now).await;
        assert_eq!(store.remove(&third.id).await, Some(third.clone()));
        assert!(store.query(&third.id, now).await.is_none());
        assert!(store.query(&fourth.id, now).await.is_some());

        let fifth = store.create(ip("127.0.0.2"), 30, now).await;
        store.remove_by_ip(ip("127.0.0.2")).await;
        assert!(store.query(&fourth.id, now).await.is_none());
        assert!(store.query(&fifth.id, now).await.is_none());
        assert_eq!(store.len().await, 0);
        let canonical_mapped: IpAddr = "::ffff:127.0.0.2".parse().expect("mapped");
        let sixth = store.create(canonical_mapped, 30, now).await;
        assert_eq!(sixth.source_ip, ip("127.0.0.2"));
        store.remove_by_ip(ip("127.0.0.2")).await;
        assert!(store.query(&sixth.id, now).await.is_none());
    }

    #[tokio::test]
    async fn purge_expired_removes_only_expired_sessions() {
        let store = SessionStore::new();
        let now = Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .single()
            .expect("timestamp");
        let _old = store.create(ip("127.0.0.1"), 1, now).await;
        let _fresh = store.create(ip("127.0.0.2"), 30, now).await;
        assert_eq!(store.purge_expired(now + Duration::seconds(2)).await, 1);
        assert_eq!(store.len().await, 1);
    }

    #[test]
    fn cookie_parsing_headers_and_csrf_constant_time_checks() {
        assert_eq!(
            parse_session_cookie("a=1; httpx_admin_session=abc123; theme=dark").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            parse_session_cookie("httpx_admin_session=abc=def").as_deref(),
            Some("abc=def")
        );
        assert_eq!(parse_session_cookie("httpx_admin_session=; other=1"), None);
        assert_eq!(parse_session_cookie("other=1"), None);
        assert_eq!(parse_session_cookie(""), None);
        let cookie = session_cookie_header("sessionid", 43200);
        assert_eq!(cookie, "httpx_admin_session=sessionid; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=43200");
        assert_eq!(
            clear_session_cookie_header(),
            "httpx_admin_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0"
        );
        assert!(verify_csrf_token("abcd", Some("abcd")));
        assert!(!verify_csrf_token("abcd", Some("abce")));
        assert!(!verify_csrf_token("abcd", Some("abc")));
        assert!(!verify_csrf_token("abcd", None));
        assert!(!verify_csrf_token("abcd", Some("")));
        assert!(!verify_csrf_token("", Some("")));
    }
}
