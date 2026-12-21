//! `httpx-types` —— 共享领域类型、配置模型与校验、API 错误、IP/白名单与目标解析工具。
//!
//! 本 crate 是 WP-01 的交付物，只包含纯数据类型与纯逻辑，不进行任何 I/O：
//!
//! - [`config`]：服务端配置 [`config::ServerConfig`] / [`config::ServerConfigPatch`]、实例配置
//!   [`config::InstanceConfig`] / [`config::InstanceCreate`] / [`config::InstancePatch`]、视图类型，
//!   默认值与范围常量，以及严格 JSON 解析、校验与 `apply` 纯函数（唯一的字段/默认值/范围口径来自
//!   `docs/config.md` §3/§4 与 `docs/api-contract.md` §4.4/§4.5）。
//! - [`error`]：管理 API 错误信封 [`error::ApiError`]、错误码 [`error::ErrorCode`] 与字段级错误
//!   [`error::FieldError`]。
//! - [`net`]：IP 规范化、白名单/CIDR 解析与匹配、指标用路径与方法规范化。
//! - [`target`]：目标地址 [`target::TargetSpec`]、`targetHost` 校验/规范化与 `Host` 头 authority 构造。
//! - [`time`]：UTC RFC3339 毫秒格式化、解析与 serde 辅助。
//!
//! 其它 crate 应通过本 crate 根的重导出或对应模块使用这些类型，不要各自复制一份校验逻辑。
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod config;
pub mod error;
pub mod net;
pub mod target;
pub mod time;

pub use config::*;
pub use error::*;
pub use net::*;
pub use target::*;
pub use time::*;
