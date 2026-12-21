//! `httpx-server` 库：服务端装配层 —— CLI/bootstrap、管理 TLS、静态托管（含 Next RSC 点分路径）、
//! 日志存储/热级别、健康检查与优雅关闭（WP-08）；后续 WP-09…WP-11 扩展认证、配置热更新、实例管理
//! 与审计/指标 API。
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod admin;
pub mod audit;
pub mod auth;
pub mod bootstrap;
pub mod cli;
pub mod config_store;
pub mod instances;
pub mod logging;
pub mod state;
pub mod tls_glue;
pub mod util;

pub use cli::Cli;
