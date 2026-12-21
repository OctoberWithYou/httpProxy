//! 认证、会话/CSRF 与登录防护（WP-09）：口令校验、会话存储、递增封禁与 `bans.json` 热加载。

pub mod bans_file;
pub mod login_guard;
pub mod password;
pub mod session;

pub use password::{constant_time_eq, verify_admin, ADMIN_PASSWORD_PHC, ADMIN_USERNAME};
