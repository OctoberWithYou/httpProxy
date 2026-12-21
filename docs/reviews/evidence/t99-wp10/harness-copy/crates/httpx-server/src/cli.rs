//! 服务端 CLI 解析（`docs/config.md` §2.1、architecture §2.3 步骤 1）。
//!
//! 选项：`--data-dir`（env `HTTPPROXY_DATA_DIR`，CLI 优先；空环境变量视为未设置）、`--admin-bind`、
//! `--admin-port`、`--static-dir`、`--help/-h`、`--version/-V`。CLI 覆盖只影响本次进程，不写回
//! `server.json`。参数非法由 clap 以退出码 2 结束；`--help`/`--version` 退出码 0。dataDir 不可写、
//! 配置非法、TLS/端口绑定失败等启动期错误由 bootstrap 返回并在 `main` 以退出码 1 结束。

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use clap::Parser;

/// `httpx-server` 命令行参数。
#[derive(Clone, Debug, Parser, PartialEq, Eq)]
#[command(
    name = "httpx-server",
    version,
    about = "httpProxy Rust 服务端：HTTPS 管理台、配置与实例管理、指标/日志/审计",
    long_about = None,
    disable_help_subcommand = true
)]
pub struct Cli {
    /// 数据目录（默认 ./data；环境变量 HTTPPROXY_DATA_DIR，优先级 CLI > env > 默认）
    #[arg(long = "data-dir", value_name = "DIR")]
    pub data_dir: Option<PathBuf>,

    /// 本次运行覆盖管理监听地址（IPv4/IPv6 字面量；默认取 server.json.adminBind 或 0.0.0.0）
    #[arg(long = "admin-bind", value_name = "IP", value_parser = parse_admin_bind)]
    pub admin_bind: Option<String>,

    /// 本次运行覆盖管理端口（1–65535；默认取 server.json.adminPort 或 9443）
    #[arg(long = "admin-port", value_name = "PORT", value_parser = parse_admin_port)]
    pub admin_port: Option<u16>,

    /// Next.js 静态导出目录（默认 ./web/out，相对 cwd；不存在不阻止启动，静态页 404）
    #[arg(long = "static-dir", value_name = "DIR")]
    pub static_dir: Option<PathBuf>,
}

impl Cli {
    /// 解析 dataDir：`--data-dir` > 非空 `HTTPPROXY_DATA_DIR` > `./data`（相对 cwd，由 bootstrap 绝对化）。
    pub fn resolved_data_dir(&self) -> PathBuf {
        let env_value = std::env::var("HTTPPROXY_DATA_DIR").ok();
        resolve_data_dir(self.data_dir.as_deref(), env_value.as_deref())
    }
}

/// 纯函数：按 CLI > env > 默认 解析 dataDir；环境变量为空串（或全空白）视为未设置。
pub fn resolve_data_dir(cli_value: Option<&Path>, env_value: Option<&str>) -> PathBuf {
    if let Some(path) = cli_value {
        return path.to_path_buf();
    }
    if let Some(value) = env_value {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    PathBuf::from("./data")
}

/// clap value_parser：`adminBind` 必须是合法 IPv4/IPv6 字面量（含 `0.0.0.0`/`::`）；不含端口、主机名或空白。
pub fn parse_admin_bind(value: &str) -> Result<String, String> {
    if value.parse::<IpAddr>().is_err() {
        return Err(format!(
            "非法 adminBind {value:?}：必须是 IPv4/IPv6 字面量（如 0.0.0.0、::、127.0.0.1），不能含端口/主机名/空白"
        ));
    }
    Ok(value.to_owned())
}

/// clap value_parser：`adminPort` 必须是 1–65535 的十进制整数；0、越界与非数字均拒绝。
pub fn parse_admin_port(value: &str) -> Result<u16, String> {
    let port: u32 = value
        .parse()
        .map_err(|_| format!("非法 adminPort {value:?}：必须是 1–65535 的整数"))?;
    if !(1..=65535).contains(&port) {
        return Err(format!("非法 adminPort {value:?}：必须在 1–65535 之间"));
    }
    Ok(port as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    #[test]
    fn help_and_version_exit_zero_and_invalid_arguments_exit_two() {
        let help = Cli::try_parse_from(["httpx-server", "--help"]).expect_err("help exits early");
        assert_eq!(help.kind(), ErrorKind::DisplayHelp);
        assert_eq!(help.exit_code(), 0);
        let short_help = Cli::try_parse_from(["httpx-server", "-h"]).expect_err("short help");
        assert_eq!(short_help.exit_code(), 0);
        let version =
            Cli::try_parse_from(["httpx-server", "--version"]).expect_err("version exits early");
        assert_eq!(version.kind(), ErrorKind::DisplayVersion);
        assert_eq!(version.exit_code(), 0);

        for args in [
            vec!["httpx-server", "--unknown-option"],
            vec!["httpx-server", "positional"],
            vec!["httpx-server", "--admin-port"],
            vec!["httpx-server", "--admin-port", "0"],
            vec!["httpx-server", "--admin-port", "65536"],
            vec!["httpx-server", "--admin-port", "abc"],
            vec!["httpx-server", "--admin-bind", "localhost"],
            vec!["httpx-server", "--admin-bind", "0.0.0.0:80"],
            vec!["httpx-server", "--admin-bind", " 0.0.0.0"],
        ] {
            let error = Cli::try_parse_from(&args).expect_err("invalid CLI must fail");
            assert_eq!(
                error.exit_code(),
                2,
                "args={args:?} kind={:?}",
                error.kind()
            );
        }
    }

    #[test]
    fn valid_options_parse_and_keep_raw_values() {
        let cli = Cli::try_parse_from([
            "httpx-server",
            "--data-dir",
            "tmp/data",
            "--admin-bind",
            "::1",
            "--admin-port",
            "18443",
            "--static-dir",
            "web/custom-out",
        ])
        .expect("valid CLI");
        assert_eq!(cli.data_dir, Some(PathBuf::from("tmp/data")));
        assert_eq!(cli.admin_bind.as_deref(), Some("::1"));
        assert_eq!(cli.admin_port, Some(18443));
        assert_eq!(cli.static_dir, Some(PathBuf::from("web/custom-out")));

        let defaults = Cli::try_parse_from(["httpx-server"]).expect("defaults");
        assert_eq!(defaults.data_dir, None);
        assert_eq!(defaults.admin_bind, None);
        assert_eq!(defaults.admin_port, None);
        assert_eq!(defaults.static_dir, None);
        assert_eq!(parse_admin_port("1"), Ok(1));
        assert_eq!(parse_admin_port("65535"), Ok(65535));
        assert_eq!(parse_admin_bind("0.0.0.0"), Ok("0.0.0.0".to_owned()));
        assert_eq!(parse_admin_bind("::"), Ok("::".to_owned()));
    }

    #[test]
    fn data_dir_precedence_is_cli_then_non_empty_env_then_default() {
        assert_eq!(
            resolve_data_dir(Some(Path::new("cli-dir")), Some("env-dir")),
            PathBuf::from("cli-dir")
        );
        assert_eq!(
            resolve_data_dir(None, Some("env-dir")),
            PathBuf::from("env-dir")
        );
        assert_eq!(resolve_data_dir(None, Some("")), PathBuf::from("./data"));
        assert_eq!(resolve_data_dir(None, Some("   ")), PathBuf::from("./data"));
        assert_eq!(resolve_data_dir(None, None), PathBuf::from("./data"));
        let cli = Cli::try_parse_from(["httpx-server", "--data-dir", "x"]).expect("cli");
        assert_eq!(cli.resolved_data_dir(), PathBuf::from("x"));
    }
}
