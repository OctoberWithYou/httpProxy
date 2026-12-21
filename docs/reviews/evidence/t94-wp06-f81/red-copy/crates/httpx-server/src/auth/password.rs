//! 管理口令校验（architecture §6.4、R-13/AC-13.x）。
//!
//! 源码与二进制只保存 Argon2id PHC 常量（固定随机 salt，不含明文口令）；测试中的默认口令字面量仅
//! 位于 `#[cfg(test)]`，用于验证正确凭据。`verify_admin` 无论用户名是否正确都**总是**执行一次
//! Argon2 校验，再用常量时间字节比较核对用户名，避免通过耗时区分“用户名错误/口令错误”。
use argon2::password_hash::{PasswordHash, PasswordVerifier};
use argon2::Argon2;

/// 唯一管理员用户名（精确、区分大小写）。
pub const ADMIN_USERNAME: &str = "admin";

/// 管理员口令的 Argon2id PHC（默认口令见需求/用户说明；绝不在此处写明文）。
/// 生成方式：`Argon2::default().hash_password` + 固定 16 字节随机 salt，参数随 PHC 记录。
pub const ADMIN_PASSWORD_PHC: &str = "$argon2id$v=19$m=19456,t=2,p=1$aHR0cHgtd3AwOS1zYWx0$KZm/cZs5C0v7GqZfT2TcJTzEB7FkWBZeLBI7XHWgR/I";

/// 常量时间字节比较：长度不等直接返回 false；等长逐字节异或累计（不提前退出）。
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left_byte, right_byte) in left.iter().zip(right.iter()) {
        difference |= left_byte ^ right_byte;
    }
    difference == 0
}

/// 校验管理员凭据：**总是**对 PHC 执行 Argon2id 验证（即使用户名错误/空串），随后常量时间比较
/// 用户名；两个结果按位与（不短路）。
pub fn verify_admin(username: &str, password: &str) -> bool {
    let parsed = PasswordHash::new(ADMIN_PASSWORD_PHC);
    let password_ok = match parsed {
        Ok(hash) => Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok(),
        Err(_) => false,
    };
    let username_ok = constant_time_eq(username.as_bytes(), ADMIN_USERNAME.as_bytes());
    password_ok & username_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_DEFAULT_PASSWORD: &str = "Liang12123";

    #[test]
    fn default_admin_credentials_verify() {
        assert!(verify_admin(ADMIN_USERNAME, TEST_DEFAULT_PASSWORD));
        assert!(!ADMIN_PASSWORD_PHC.contains(TEST_DEFAULT_PASSWORD));
        assert!(ADMIN_PASSWORD_PHC.starts_with("$argon2id$v=19$"));
    }

    #[test]
    fn wrong_password_username_case_and_empty_values_are_rejected() {
        assert!(!verify_admin("admin", "wrong-password"));
        assert!(!verify_admin("admin", "Liang12123 "));
        assert!(!verify_admin("Admin", TEST_DEFAULT_PASSWORD));
        assert!(!verify_admin("ADMIN", TEST_DEFAULT_PASSWORD));
        assert!(!verify_admin("other", TEST_DEFAULT_PASSWORD));
        assert!(!verify_admin("", TEST_DEFAULT_PASSWORD));
        assert!(!verify_admin("admin", ""));
        assert!(!verify_admin("", ""));
        assert!(!verify_admin(" admin", TEST_DEFAULT_PASSWORD));
    }

    #[test]
    fn constant_time_eq_matches_equality_semantics() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
        assert!(constant_time_eq(b"", b""));
        assert!(!constant_time_eq(b"", b"a"));
    }
}
