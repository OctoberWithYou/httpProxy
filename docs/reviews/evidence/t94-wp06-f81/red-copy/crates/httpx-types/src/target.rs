//! 目标地址模型与工具：`TargetSpec`、`targetHost` 校验与规范化、`Host` 头 authority 构造。
//!
//! 规则来源：`docs/config.md` §4.2、`docs/requirements.md` R-38/R-70/R-84、`docs/architecture.md` §9.6。
//! 目标校验只做语法判断，**不探测可达性**（目标暂时离线仍可创建并启动实例）。

use std::net::{IpAddr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::config::TargetScheme;
use crate::net::normalize_ip;

/// `targetHost` 允许的最大字符数（Unicode 标量个数；主机名/IP 字面量均受此上限约束）。
pub const TARGET_HOST_MAX_CHARS: usize = 253;

/// 单个 DNS 标签的最大字符数（RFC 1035）。
const MAX_HOST_LABEL_CHARS: usize = 63;

/// 实例的转发目标规格（由 `InstanceConfig` 投影而来，供隧道客户端构造上游请求）。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSpec {
    /// 目标协议：`http` 或 `https`。
    pub scheme: TargetScheme,
    /// 目标主机（规范化后的主机名、IPv4 或 IPv6 字面量；IPv6 不带方括号）。
    pub host: String,
    /// 目标端口（1–65535）。
    pub port: u16,
    /// 仅对 `https` 目标有意义：是否跳过目标证书链与主机名校验。
    pub tls_insecure: bool,
}

impl TargetSpec {
    /// 以给定字段构造目标规格（不做校验；调用方应保证来自已校验的实例配置）。
    pub fn new(
        scheme: TargetScheme,
        host: impl Into<String>,
        port: u16,
        tls_insecure: bool,
    ) -> Self {
        Self {
            scheme,
            host: host.into(),
            port,
            tls_insecure,
        }
    }

    /// 返回写入上游 `Host` 头的 authority（目标端口为 scheme 默认端口时省略端口；IPv6 加方括号）。
    pub fn authority(&self) -> String {
        authority_for_host_header(&self.host, self.port, self.scheme)
    }
}

/// 校验 `targetHost`：必须是非空、≤253 字符的主机名、IPv4 或 IPv6 字面量。
///
/// 拒绝：空串、首尾/内部空白、控制字符、`/`、`?`、`#`、`@`、`[`、`]`、`\`、scheme、路径、
/// 端口（`example.com:80`）；IPv6 必须是不带方括号的字面量（如 `::1`）。主机名仅允许 ASCII
/// 字母/数字/连字符与点分隔的标签（标签 1–63 字符、不以连字符开头或结尾），且纯数字加点的
/// 非 IPv4 形式（如 `999.1.1.1`）视为非法。合法示例：`localhost`、`example.com`、`127.0.0.1`、
/// `::1`、`2001:db8::1`。
pub fn validate_target_host(host: &str) -> Result<(), String> {
    if host.is_empty() {
        return Err("targetHost 不能为空".to_owned());
    }
    if host.chars().count() > TARGET_HOST_MAX_CHARS {
        return Err(format!(
            "targetHost 长度不能超过 {TARGET_HOST_MAX_CHARS} 个字符"
        ));
    }
    if host.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err("targetHost 不能包含空白或控制字符".to_owned());
    }
    if let Some(forbidden) = host
        .chars()
        .find(|ch| matches!(ch, '/' | '?' | '#' | '@' | '[' | ']' | '\\'))
    {
        return Err(format!(
            "targetHost 不能包含 {forbidden:?}（不允许 scheme、路径、查询或方括号）"
        ));
    }
    // 合法 IPv4/IPv6 字面量直接通过（IPv6 中的冒号属于字面量本身）。
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    if host.contains(':') {
        return Err("targetHost 不能包含端口；IPv6 字面量请不带方括号（如 ::1）".to_owned());
    }
    if !host.is_ascii() {
        return Err("targetHost 主机名必须是 ASCII（国际化域名请使用 punycode）".to_owned());
    }

    let mut all_numeric_labels = true;
    for label in host.split('.') {
        if label.is_empty() {
            return Err("targetHost 主机名不能包含空标签（例如开头/结尾的点或连续点）".to_owned());
        }
        if label.len() > MAX_HOST_LABEL_CHARS {
            return Err(format!(
                "targetHost 主机名标签长度不能超过 {MAX_HOST_LABEL_CHARS} 个字符"
            ));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err("targetHost 主机名标签不能以连字符开头或结尾".to_owned());
        }
        if !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("targetHost 主机名只能包含 ASCII 字母、数字、连字符与点".to_owned());
        }
        if !label.bytes().all(|byte| byte.is_ascii_digit()) {
            all_numeric_labels = false;
        }
    }
    if all_numeric_labels {
        return Err("targetHost 必须是合法的 IPv4/IPv6 地址或主机名".to_owned());
    }
    Ok(())
}

/// 规范化 `targetHost`：去除首尾空白；若为 IP 字面量则按 [`normalize_ip`] 规范化（IPv4-mapped
/// IPv6 折叠为 IPv4、IPv6 压缩小写），否则转 ASCII 小写。仅做形式归一，不做合法性校验——调用方
/// 应先用 [`validate_target_host`] 校验；带方括号的输入不会被静默接受为合法配置。
pub fn normalize_target_host(host: &str) -> String {
    let trimmed = host.trim();
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return normalize_ip(ip);
    }
    trimmed.to_ascii_lowercase()
}

/// 构造转发给目标的 `Host` 头 authority：主机名/ IPv4 原样，IPv6 字面量加 `[]`；目标端口等于
/// scheme 默认端口（`http` 80、`https` 443）时省略端口，否则追加 `:{port}`。
///
/// 例：`("example.com", 80, Http)` → `"example.com"`；`("example.com", 8080, Http)` →
/// `"example.com:8080"`；`("::1", 443, Https)` → `"[::1]"`；`("::1", 8443, Https)` → `"[::1]:8443"`。
pub fn authority_for_host_header(host: &str, port: u16, scheme: TargetScheme) -> String {
    let normalized = normalize_target_host(host);
    let host_part = if normalized.parse::<Ipv6Addr>().is_ok() {
        format!("[{normalized}]")
    } else {
        normalized
    };
    if port == scheme.default_port() {
        host_part
    } else {
        format!("{host_part}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_contract_valid_hosts() {
        for host in [
            "localhost",
            "LOCALHOST",
            "example.com",
            "sub.example.com",
            "127.0.0.1",
            "10.20.30.40",
            "::1",
            "2001:db8::1",
            "2001:DB8::1",
            "::ffff:127.0.0.1",
            "a",
            "a-b.c-d",
            "node1",
            "123.example.com",
        ] {
            assert!(
                validate_target_host(host).is_ok(),
                "{host:?} should be valid: {:?}",
                validate_target_host(host)
            );
        }
    }

    #[test]
    fn rejects_contract_invalid_hosts_and_explains_why() {
        let long_label = format!("{}.com", "a".repeat(64));
        let long_host = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63)
        );
        let too_long = "a".repeat(254);
        for host in [
            "",
            " ",
            " localhost",
            "localhost ",
            "a b",
            "https://example.com",
            "example.com/path",
            "example.com:80",
            "[::1]",
            "host?x",
            "host?q=1",
            "user@host",
            "host#frag",
            "bad\\host",
            "::g",
            ":::",
            "999.1.1.1",
            "127.0.0.1.",
            ".example.com",
            "example..com",
            "-bad.example.com",
            "bad-.example.com",
            "under_score.example.com",
            "中文.example.com",
            "local host",
            "foo\tbar",
            long_label.as_str(),
            long_host.as_str(),
            too_long.as_str(),
        ] {
            let result = validate_target_host(host);
            assert!(result.is_err(), "{host:?} should be rejected");
            assert!(!result.expect_err("invalid host").is_empty());
        }
    }

    #[test]
    fn normalize_target_host_canonicalizes_ip_literals_and_lowercases_names() {
        assert_eq!(normalize_target_host("localhost"), "localhost");
        assert_eq!(normalize_target_host("  Example.COM "), "example.com");
        assert_eq!(normalize_target_host("2001:0DB8::1"), "2001:db8::1");
        assert_eq!(normalize_target_host("0:0:0:0:0:0:0:1"), "::1");
        assert_eq!(normalize_target_host("::ffff:127.0.0.1"), "127.0.0.1");
        assert_eq!(normalize_target_host("127.0.0.1"), "127.0.0.1");
    }

    #[test]
    fn authority_omits_default_ports_and_brackets_ipv6() {
        assert_eq!(
            authority_for_host_header("example.com", 80, TargetScheme::Http),
            "example.com"
        );
        assert_eq!(
            authority_for_host_header("example.com", 443, TargetScheme::Https),
            "example.com"
        );
        assert_eq!(
            authority_for_host_header("example.com", 8080, TargetScheme::Http),
            "example.com:8080"
        );
        assert_eq!(
            authority_for_host_header("example.com", 80, TargetScheme::Https),
            "example.com:80"
        );
        assert_eq!(
            authority_for_host_header("Example.COM", 443, TargetScheme::Https),
            "example.com"
        );
        assert_eq!(
            authority_for_host_header("127.0.0.1", 80, TargetScheme::Http),
            "127.0.0.1"
        );
        assert_eq!(
            authority_for_host_header("127.0.0.1", 18080, TargetScheme::Http),
            "127.0.0.1:18080"
        );
        assert_eq!(
            authority_for_host_header("::1", 80, TargetScheme::Http),
            "[::1]"
        );
        assert_eq!(
            authority_for_host_header("::1", 443, TargetScheme::Https),
            "[::1]"
        );
        assert_eq!(
            authority_for_host_header("::1", 8443, TargetScheme::Https),
            "[::1]:8443"
        );
        assert_eq!(
            authority_for_host_header("2001:DB8::1", 8080, TargetScheme::Http),
            "[2001:db8::1]:8080"
        );
        assert_eq!(
            authority_for_host_header("::ffff:127.0.0.1", 8080, TargetScheme::Http),
            "127.0.0.1:8080"
        );
    }

    #[test]
    fn target_spec_authority_and_serde_use_camel_case_fields() {
        let spec = TargetSpec::new(TargetScheme::Https, "::1", 8443, true);
        assert_eq!(spec.authority(), "[::1]:8443");
        let value = serde_json::to_value(&spec).expect("serializable");
        assert_eq!(
            value,
            serde_json::json!({"scheme": "https", "host": "::1", "port": 8443, "tlsInsecure": true})
        );
        let decoded: TargetSpec = serde_json::from_value(value).expect("deserializable");
        assert_eq!(decoded, spec);
    }
}
