//! 日志脱敏兜底（architecture §10.4/§11.5）：即使在构造日志时遗漏，落盘与查询返回前也会尽力
//! 将常见秘密形态（`password=...`、`tunnelToken=...`、`"token":"..."`、`Authorization: Bearer ...`、
//! `Cookie: ...`、`csrfToken`、`session` 等）替换为 `***`。业务代码仍必须遵循“不把秘密传入日志字段”
//! 的第一原则；本函数不是加密或结构化 DLP，只处理文本形态。

/// 敏感键（长键优先，避免 `token` 抢先匹配 `tunnelToken`/`csrfToken`）。
const SENSITIVE_KEYS: [&str; 20] = [
    "set-cookie",
    "set_cookie",
    "authorization",
    "proxy-authorization",
    "x-csrf-token",
    "csrf-token",
    "tunneltoken",
    "tunnel_token",
    "session_id",
    "sessionid",
    "csrf_token",
    "csrftoken",
    "password",
    "passwd",
    "cookie",
    "secret",
    "token",
    "session",
    "api_key",
    "apikey",
];

fn is_value_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\r' | b'\n' | b',' | b';' | b'}' | b']' | b')' | b'&'
    )
}

/// 对日志文本做脱敏兜底：识别敏感键后的 `:`/`=` 值（支持带引号 JSON/属性、`Bearer`/`Basic` 认证值）
/// 并替换为 `***`；不是敏感赋值的普通文本原样保留。始终返回合法 UTF-8。
pub fn redact_sensitive(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0usize;

    while cursor < input.len() {
        let mut found: Option<(usize, &str)> = None;
        for key in SENSITIVE_KEYS {
            if let Some(relative) = lower[cursor..].find(key) {
                let position = cursor + relative;
                // 仅匹配词首（前一字节不是 ASCII 字母数字），避免把 "mytoken" 中段误当键；
                // 允许下划线前缀，使 access_token / refresh_token 中的 token 也能被兜底。
                let word_start = position == 0 || !bytes[position - 1].is_ascii_alphanumeric();
                if word_start && found.is_none_or(|(best, _)| position < best) {
                    found = Some((position, key));
                }
            }
        }
        let Some((key_start, key)) = found else {
            output.push_str(&input[cursor..]);
            break;
        };
        let key_end = key_start + key.len();
        output.push_str(&input[cursor..key_start]);

        // 键后允许右引号/空格再跟 `:` 或 `=`；不满足则不是敏感赋值，仅原样输出键并继续。
        let mut index = key_end;
        if index < bytes.len() && (bytes[index] == b'"' || bytes[index] == b'\'') {
            index += 1;
        }
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        let Some(delimiter) = bytes
            .get(index)
            .copied()
            .filter(|byte| matches!(byte, b':' | b'='))
        else {
            output.push_str(&input[key_start..key_end]);
            cursor = key_end;
            continue;
        };
        let _ = delimiter;
        index += 1;
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        let value_start = index;
        let mut value_end = value_start;
        let quote = bytes
            .get(value_start)
            .copied()
            .filter(|byte| matches!(byte, b'"' | b'\''));
        if let Some(quote) = quote {
            value_end += 1;
            while value_end < bytes.len() && bytes[value_end] != quote {
                value_end += 1;
            }
            if value_end < bytes.len() {
                value_end += 1;
            }
        } else {
            let remaining_lower = lower.get(value_start..).unwrap_or("");
            if remaining_lower.starts_with("bearer ") {
                value_end += "bearer ".len();
                while value_end < bytes.len() && bytes[value_end] == b' ' {
                    value_end += 1;
                }
            } else if remaining_lower.starts_with("basic ") {
                value_end += "basic ".len();
                while value_end < bytes.len() && bytes[value_end] == b' ' {
                    value_end += 1;
                }
            }
            while value_end < bytes.len() && !is_value_delimiter(bytes[value_end]) {
                value_end += 1;
            }
        }
        // Cookie/Set-Cookie 允许 `; ` 分隔多个键值对或属性（如 `sid=...; theme=...; Path=/; HttpOnly`）。
        // 首值之后继续吞掉同一行内以 `;` 分隔的所有 cookie 对/属性，避免只遮住第一个值而泄露后续值。
        if matches!(key, "cookie" | "set-cookie") {
            loop {
                let mut probe = value_end;
                while probe < bytes.len() && matches!(bytes[probe], b' ' | b'\t') {
                    probe += 1;
                }
                if bytes.get(probe) != Some(&b';') {
                    break;
                }
                probe += 1;
                while probe < bytes.len() && matches!(bytes[probe], b' ' | b'\t') {
                    probe += 1;
                }
                let attribute_start = probe;
                while probe < bytes.len()
                    && bytes[probe] != b';'
                    && bytes[probe] != b'\r'
                    && bytes[probe] != b'\n'
                    && !matches!(bytes[probe], b'}' | b']' | b')' | b'&')
                {
                    probe += 1;
                }
                if probe == attribute_start {
                    break;
                }
                value_end = probe;
            }
        }
        output.push_str(&input[key_start..value_start]);
        if let Some(quote) = quote {
            output.push(quote as char);
        }
        output.push_str("***");
        if let Some(quote) = quote {
            output.push(quote as char);
        }
        cursor = value_end;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_secret_assignments_and_preserves_other_text() {
        let cases = [
            ("password=hunter2 user=alice", "password=*** user=alice"),
            (
                "{\"tunnelToken\":\"SECRET-TOKEN\",\"port\":8080}",
                "{\"tunnelToken\":\"***\",\"port\":8080}",
            ),
            (
                "Authorization: Bearer abc.def.ghi status=401",
                "Authorization: *** status=401",
            ),
            ("cookie=sessionid1234 path=/x", "cookie=*** path=/x"),
            ("token = 'quoted secret' ok", "token = '***' ok"),
            ("csrfToken=deadbeef&x=1", "csrfToken=***&x=1"),
            ("Cookie: sid=first; theme=dark; auth=SECOND", "Cookie: ***"),
            (
                "Set-Cookie: sid=abc; Path=/; HttpOnly; Secure",
                "Set-Cookie: ***",
            ),
            (
                "Set-Cookie: sid=\"a;b\"; Expires=Wed, 21 Oct 2026 07:28:00 GMT; Secure",
                "Set-Cookie: ***",
            ),
            ("cookie=a=1; b=2", "cookie=***"),
            ("access_token=abc123 ok", "access_token=*** ok"),
            ("X-CSRF-Token: csrf-secret", "X-CSRF-Token: ***"),
        ];
        for (input, expected) in cases {
            assert_eq!(redact_sensitive(input), expected, "input={input}");
        }
        assert_eq!(
            redact_sensitive("request completed status=200"),
            "request completed status=200"
        );
        assert_eq!(
            redact_sensitive("说明：密码保护页面 中文内容保留"),
            "说明：密码保护页面 中文内容保留"
        );
        assert_eq!(
            redact_sensitive("tokens are not secrets here"),
            "tokens are not secrets here"
        );
    }

    #[test]
    fn redaction_is_stable_for_repeated_or_embedded_keys() {
        let input = "password=a password=b Authorization: Bearer t1\tCookie: sid1\n";
        let redacted = redact_sensitive(input);
        assert!(!redacted.contains("password=a"));
        assert!(!redacted.contains("password=b"));
        assert!(!redacted.contains("t1"));
        assert!(!redacted.contains("sid1"));
        assert_eq!(redacted.matches("***").count(), 4, "redacted={redacted}");
    }
}
