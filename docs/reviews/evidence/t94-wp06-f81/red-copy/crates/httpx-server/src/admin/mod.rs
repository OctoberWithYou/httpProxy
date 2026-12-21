//! 管理面模块：Router 骨架、静态资源托管与安全响应头（WP-08）；后续 WP-09/WP-11 增加认证与管理 API。

pub mod handlers;
pub mod middleware;
pub mod router;
pub mod security_headers;
pub mod static_files;

pub use router::build_router;
pub use security_headers::security_headers;
pub use static_files::{StaticFailure, StaticFiles, StaticResolution};
