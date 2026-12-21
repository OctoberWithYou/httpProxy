//! `httpx-client` CLI 参数模型与校验（config.md §6、R-52；architecture §9.6）。
//!
//! 解析策略：使用 clap derive 生成帮助/版本/类型校验；但**不调用** clap 的自动退出路径
//! （`try_parse_from`），把用法错误统一映射为退出码 4（clap 默认 2 不符合本项目契约），
//! 把 `--help`/`--version` 映射为退出码 0。所有错误/帮助文本均不含令牌值。

use std::ffi::OsString;
use std::fmt;
use std::net::IpAddr;
use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, ValueEnum};

/// 令牌环境变量名（`--token` 未提供时回退读取；CLI 优先）。
pub const ENV_TOKEN: &str = "HTTPPROXY_TUNNEL_TOKEN";

/// 退出码 0：正常退出（收到 SIGINT/SIGTERM）。
pub const EXIT_OK: u8 = 0;
/// 退出码 1：其他致命本地错误（协议版本不兼容/协议错误/内部错误）。
pub const EXIT_FATAL: u8 = 1;
/// 退出码 2：令牌被拒绝（AUTH_FAILED，含令牌轮换/格式非法）。
pub const EXIT_AUTH_REJECTED: u8 = 2;
/// 退出码 3：服务端 TLS 证书/主机名校验失败。
pub const EXIT_TLS_VERIFY: u8 = 3;
/// 退出码 4：参数/用法错误。
pub const EXIT_USAGE: u8 = 4;

/// `--client-id` 最大字节数（CLIENT_HELLO 字段上限 64）。
pub const MAX_CLIENT_ID_BYTES: usize = 64;

/// 服务端 `tunnelToken` 在 CLIENT_HELLO 中的合法字节长度范围。
pub const MIN_TOKEN_BYTES: usize = 16;
/// 服务端 `tunnelToken` 在 CLIENT_HELLO 中的合法字节长度上限。
pub const MAX_TOKEN_BYTES: usize = 128;

/// `--log-level` 允许值；映射到 tracing 级别并设置全局最大级别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum LogLevel {
    /// 跟踪（最详细）。
    Trace,
    /// 调试。
    Debug,
    /// 信息（默认）。
    Info,
    /// 警告。
    Warn,
    /// 错误。
    Error,
}

impl LogLevel {
    /// 转为 tracing 的最大级别（用于 `with_max_level`）。
    pub fn as_tracing(self) -> tracing::Level {
        match self {
            Self::Trace => tracing::Level::TRACE,
            Self::Debug => tracing::Level::DEBUG,
            Self::Info => tracing::Level::INFO,
            Self::Warn => tracing::Level::WARN,
            Self::Error => tracing::Level::ERROR,
        }
    }

    /// 小写名称（日志/诊断用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 解析 `--server-port`：必须是 1–65535 的十进制整数（0、负数、越界、非数字均拒绝）。
pub fn parse_server_port(value: &str) -> Result<u16, String> {
    let port: u16 = value
        .parse()
        .map_err(|_| "端口必须是 1-65535 的整数".to_owned())?;
    if port == 0 {
        return Err("端口必须在 1-65535 之间".to_owned());
    }
    Ok(port)
}

/// `httpx-client` 命令行选项（无任何目标参数；目标由服务端 `AUTH_OK` 下发）。
#[derive(Parser, Clone)]
#[command(
    name = "httpx-client",
    version,
    about = "httpProxy 无界面隧道客户端：TLS 认证、自动重连、脱敏日志（目标由服务端下发）",
    long_about = None
)]
pub struct Cli {
    /// 服务端主机名或 IP（用于 TCP 连接、TLS SNI 与证书主机名校验）
    #[arg(long, value_name = "HOST")]
    pub server_host: String,
    /// 实例 tunnelPort（1-65535）
    #[arg(long, value_name = "PORT", value_parser = parse_server_port)]
    pub server_port: u16,
    /// 实例 tunnelToken（未提供时回退环境变量 HTTPPROXY_TUNNEL_TOKEN；建议使用环境变量，CLI 优先）
    #[arg(long, value_name = "TOKEN")]
    pub token: Option<String>,
    /// 自定义信任锚 CA PEM 文件路径（替换系统根，仍校验主机名与证书有效期）
    #[arg(long, value_name = "PEM")]
    pub tls_ca: Option<PathBuf>,
    /// 跳过服务端证书链与主机名校验（仅测试/自签便利；启动时输出明确警告）
    #[arg(long)]
    pub insecure: bool,
    /// 客户端诊断 ID（0-64 字节可打印 ASCII；仅用于日志/排障，不要求唯一）
    #[arg(long, value_name = "ID", default_value = "", hide_default_value = true)]
    pub client_id: String,
    /// 日志级别（trace|debug|info|warn|error）
    #[arg(long, value_enum, value_name = "LEVEL", default_value_t = LogLevel::Info)]
    pub log_level: LogLevel,
}

/// CLI 解析结果：要么得到可运行的参数，要么已生成要输出并退出的文本（帮助/版本/用法错误）。
pub enum CliParseOutcome {
    /// 解析成功。
    Parsed(Cli),
    /// 立即打印文本并按 `exit_code` 退出（帮助/版本为 0；用法错误为 4）。
    Printed {
        /// 进程退出码（0 或 4）。
        exit_code: u8,
        /// 已渲染的完整文本（帮助/版本/错误）。
        text: String,
        /// true 写 stderr（用法错误）；false 写 stdout（--help/--version）。
        stderr: bool,
    },
}

/// 解析命令行（含 argv 首项）。永不调用 `process::exit`，也不发起任何网络/文件 I/O。
pub fn parse_cli<I, T>(args: I) -> CliParseOutcome
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    match Cli::try_parse_from(args) {
        Ok(cli) => CliParseOutcome::Parsed(cli),
        Err(err) => {
            let kind = err.kind();
            let help_or_version =
                matches!(kind, ErrorKind::DisplayHelp | ErrorKind::DisplayVersion);
            let stderr = err.use_stderr();
            let text = err.render().to_string();
            CliParseOutcome::Printed {
                exit_code: if help_or_version { EXIT_OK } else { EXIT_USAGE },
                text,
                stderr,
            }
        }
    }
}

/// 用法提示（打印到 stderr 的参数错误后；不含任何令牌）。
pub fn usage_hint() -> String {
    Cli::command().render_usage().to_string()
}

/// 令牌来源解析：CLI `--token` 优先于环境变量；两者都没有或为空 → 用法错误。
///
/// 返回的错误消息只说明缺少令牌/为空，不回显任何令牌内容。
pub fn resolve_token(
    cli_token: Option<String>,
    env_token: Option<String>,
) -> Result<String, String> {
    match cli_token {
        Some(token) if token.is_empty() => Err("--token 不能为空字符串".to_owned()),
        Some(token) => Ok(token),
        None => match env_token {
            Some(token) if !token.is_empty() => Ok(token),
            _ => Err(format!("缺少令牌：请使用 --token 或环境变量 {ENV_TOKEN}")),
        },
    }
}

/// 已通过 CLI 层校验的运行时配置。`Debug` 手写以遮蔽令牌，防止误打日志。
#[derive(Clone)]
pub struct ClientSettings {
    /// TCP 连接/TLS SNI/主机名校验目标（已去除首尾空白并规范化 IPv6 方括号）。
    pub server_host: String,
    /// 服务端 tunnelPort（1–65535）。
    pub server_port: u16,
    /// 实例 tunnelToken（秘密；不进入日志/帮助/错误）。
    pub token: String,
    /// 可选自定义 CA PEM 路径。
    pub tls_ca: Option<PathBuf>,
    /// 显式跳过证书/主机名校验（启动时 warn）。
    pub insecure: bool,
    /// 诊断 clientId（0–64 字节可打印 ASCII）。
    pub client_id: String,
    /// 日志最大级别。
    pub log_level: LogLevel,
}

impl fmt::Debug for ClientSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientSettings")
            .field("server_host", &self.server_host)
            .field("server_port", &self.server_port)
            .field("token", &"***")
            .field("tls_ca", &self.tls_ca)
            .field("insecure", &self.insecure)
            .field("client_id", &self.client_id)
            .field("log_level", &self.log_level)
            .finish()
    }
}

impl ClientSettings {
    /// 从已解析的 CLI 与环境变量令牌构造配置；执行全部参数级校验。
    ///
    /// 校验失败返回不含秘密的用法错误信息（调用方输出用法并以退出码 4 退出）。
    /// 注意：令牌长度/格式是否合法不在此处拒绝——长度不在 16–128 的非空令牌归类为“令牌被拒绝”
    /// （退出码 2），以免把错误令牌误报为用法错误（AC-61.1 错误令牌 → 2）。
    pub fn from_cli(cli: Cli, env_token: Option<String>) -> Result<Self, String> {
        let token = resolve_token(cli.token, env_token)?;
        let trimmed_host = cli.server_host.trim();
        if trimmed_host.is_empty() {
            return Err("--server-host 不能为空".to_owned());
        }
        // IPv6 字面量允许 `[::1]` 形式：SNI/IP SAN 与 TCP 连接统一使用去掉方括号的形式。
        let host = match trimmed_host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            Some(inner) if inner.parse::<IpAddr>().is_ok() => inner.to_owned(),
            _ => trimmed_host.to_owned(),
        };
        // 主机名语法错误视为参数错误（退出码 4），避免启动后陷入无意义的 DNS 重试。
        if let Err(err) = httpx_tls::server_name(&host) {
            return Err(format!("非法 --server-host: {err}"));
        }
        if cli.client_id.len() > MAX_CLIENT_ID_BYTES {
            return Err(format!(
                "--client-id 超过 {MAX_CLIENT_ID_BYTES} 字节上限（实际 {} 字节）",
                cli.client_id.len()
            ));
        }
        if !cli
            .client_id
            .bytes()
            .all(|byte| (0x20..=0x7e).contains(&byte))
        {
            return Err("--client-id 只能包含可打印 ASCII 字符（0x20-0x7E）".to_owned());
        }
        Ok(Self {
            server_host: host,
            server_port: cli.server_port,
            token,
            tls_ca: cli.tls_ca,
            insecure: cli.insecure,
            client_id: cli.client_id,
            log_level: cli.log_level,
        })
    }

    /// 令牌字节长度是否满足 CLIENT_HELLO 的 16–128 字节约束。
    ///
    /// `false` 表示服务端必然无法接受该令牌；客户端在连接前记录“令牌被拒绝”并以退出码 2 结束，
    /// 不发送无法编码的 CLIENT_HELLO，也不把令牌内容写入日志。
    pub fn token_format_valid(&self) -> bool {
        (MIN_TOKEN_BYTES..=MAX_TOKEN_BYTES).contains(&self.token.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_args() -> Vec<&'static str> {
        vec![
            "httpx-client",
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "0123456789abcdef",
        ]
    }

    #[test]
    fn clap_definition_is_valid_and_parses_defaults() {
        Cli::command().debug_assert();
        let parsed = match parse_cli(base_args()) {
            CliParseOutcome::Parsed(cli) => cli,
            CliParseOutcome::Printed { text, .. } => panic!("valid args rejected: {text}"),
        };
        assert_eq!(parsed.server_host, "127.0.0.1");
        assert_eq!(parsed.server_port, 443);
        assert_eq!(parsed.token.as_deref(), Some("0123456789abcdef"));
        assert_eq!(parsed.tls_ca, None);
        assert!(!parsed.insecure);
        assert!(parsed.client_id.is_empty());
        assert_eq!(parsed.log_level, LogLevel::Info);
        let settings = ClientSettings::from_cli(parsed, None).expect("valid settings");
        assert_eq!(settings.server_host, "127.0.0.1");
        assert!(settings.token_format_valid());
        let debug = format!("{settings:?}");
        assert!(
            !debug.contains("0123456789abcdef"),
            "Debug must redact token: {debug}"
        );
        assert!(debug.contains("***"));
    }

    #[test]
    fn help_lists_all_options_and_has_no_target_parameters() {
        for flag in ["--help", "--version"] {
            match parse_cli(["httpx-client", flag]) {
                CliParseOutcome::Printed {
                    exit_code,
                    text,
                    stderr,
                } => {
                    assert_eq!(exit_code, EXIT_OK, "{flag} must exit 0");
                    assert!(!stderr, "{flag} prints to stdout");
                    if flag == "--help" {
                        for option in [
                            "--server-host",
                            "--server-port",
                            "--token",
                            "--tls-ca",
                            "--insecure",
                            "--client-id",
                            "--log-level",
                            "--help",
                            "--version",
                            "HTTPPROXY_TUNNEL_TOKEN",
                        ] {
                            assert!(text.contains(option), "help missing {option}: {text}");
                        }
                        for forbidden in ["--target", "--schema", "--target-host"] {
                            assert!(
                                !text.contains(forbidden),
                                "help must not expose target option {forbidden}: {text}"
                            );
                        }
                    } else {
                        assert!(text.contains("httpx-client"), "version text: {text}");
                    }
                }
                CliParseOutcome::Parsed(_) => panic!("{flag} must not parse as runnable args"),
            }
        }
    }

    #[test]
    fn missing_required_unknown_target_and_invalid_values_exit_4() {
        // 无参数（缺 host/port）：用法错误退出 4，不发起连接。
        match parse_cli(["httpx-client"]) {
            CliParseOutcome::Printed {
                exit_code,
                text,
                stderr,
            } => {
                assert_eq!(exit_code, EXIT_USAGE);
                assert!(stderr);
                assert!(
                    text.contains("--server-host") || text.contains("Usage"),
                    "{text}"
                );
            }
            CliParseOutcome::Parsed(_) => panic!("no args must fail"),
        }
        // 缺 --token 但其它必填存在：clap 解析成功，由 resolve_token/ClientSettings 报用法错误。
        let cli = match parse_cli([
            "httpx-client",
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
        ]) {
            CliParseOutcome::Parsed(cli) => cli,
            CliParseOutcome::Printed { text, .. } => panic!("unexpected clap error: {text}"),
        };
        let error = ClientSettings::from_cli(cli, None).expect_err("missing token");
        assert!(error.contains("HTTPPROXY_TUNNEL_TOKEN"), "{error}");
        assert!(!error.contains("0123456789abcdef"));

        // 未知参数（含已废弃/禁止的目标参数）→ 退出码 4；错误文本不得泄露同命令行中的令牌。
        let secret = "0123456789abcdef";
        for unknown in ["--target", "--schema", "--target-host"] {
            let args = [
                "httpx-client",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "1",
                "--token",
                secret,
                unknown,
                "x",
            ];
            match parse_cli(args) {
                CliParseOutcome::Printed {
                    exit_code,
                    text,
                    stderr,
                } => {
                    assert_eq!(exit_code, EXIT_USAGE, "{unknown} must exit 4");
                    assert!(stderr);
                    assert!(
                        !text.contains(secret),
                        "CLI error for {unknown} leaked token: {text}"
                    );
                    assert!(
                        text.contains(unknown),
                        "error should name {unknown}: {text}"
                    );
                }
                CliParseOutcome::Parsed(_) => panic!("{unknown} must be rejected"),
            }
        }
        // 非法端口/日志级别 → clap 用法错误退出 4。
        for bad in [
            vec![
                "httpx-client",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "0",
                "--token",
                secret,
            ],
            vec![
                "httpx-client",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "65536",
                "--token",
                secret,
            ],
            vec![
                "httpx-client",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "abc",
                "--token",
                secret,
            ],
            vec![
                "httpx-client",
                "--server-host",
                "127.0.0.1",
                "--server-port",
                "443",
                "--token",
                secret,
                "--log-level",
                "verbose",
            ],
        ] {
            match parse_cli(bad.clone()) {
                CliParseOutcome::Printed {
                    exit_code, text, ..
                } => {
                    assert_eq!(exit_code, EXIT_USAGE, "{bad:?} must exit 4");
                    assert!(!text.contains(secret), "error leaked token: {text}");
                }
                CliParseOutcome::Parsed(_) => panic!("{bad:?} must be rejected"),
            }
        }
    }

    #[test]
    fn token_resolution_prefers_cli_and_falls_back_to_env() {
        let secret_cli = "clitoken0123456789".to_owned();
        let secret_env = "envtoken0123456789".to_owned();
        assert_eq!(
            resolve_token(Some(secret_cli.clone()), Some(secret_env.clone())).expect("CLI wins"),
            secret_cli
        );
        assert_eq!(
            resolve_token(None, Some(secret_env.clone())).expect("env fallback"),
            secret_env
        );
        for (cli, env) in [
            (None, None),
            (None, Some(String::new())),
            (Some(String::new()), Some("envtoken0123456789".to_owned())),
        ] {
            let err = resolve_token(cli, env).expect_err("missing/empty token is a usage error");
            assert!(err.contains("令牌") || err.contains("token"), "{err}");
            assert!(
                !err.contains("envtoken0123456789"),
                "error leaked env token: {err}"
            );
        }
        // 环境变量回退的完整 settings 路径。
        let cli = match parse_cli(
            base_args()
                .into_iter()
                .filter(|arg| *arg != "--token" && *arg != "0123456789abcdef"),
        ) {
            CliParseOutcome::Parsed(cli) => cli,
            CliParseOutcome::Printed { text, .. } => panic!("unexpected: {text}"),
        };
        let settings = ClientSettings::from_cli(cli, Some("envtoken0123456789".to_owned()))
            .expect("env token fallback");
        assert_eq!(settings.token, "envtoken0123456789");
    }

    #[test]
    fn client_id_and_host_validation() {
        let make = |extra: &[&str]| {
            let mut args = base_args();
            args.extend_from_slice(extra);
            match parse_cli(args) {
                CliParseOutcome::Parsed(cli) => cli,
                CliParseOutcome::Printed { text, .. } => panic!("unexpected parse error: {text}"),
            }
        };
        // clientId 长度 64 合法、65 非法；非可打印 ASCII 非法。
        let ok_id = "a".repeat(MAX_CLIENT_ID_BYTES);
        let settings =
            ClientSettings::from_cli(make(&["--client-id", &ok_id]), None).expect("64-byte id");
        assert_eq!(settings.client_id.len(), 64);
        let too_long = "a".repeat(MAX_CLIENT_ID_BYTES + 1);
        let err = ClientSettings::from_cli(make(&["--client-id", &too_long]), None)
            .expect_err("overlong id");
        assert!(err.contains("--client-id"), "{err}");
        let err = ClientSettings::from_cli(make(&["--client-id", "bad\nid"]), None)
            .expect_err("control char id");
        assert!(err.contains("--client-id"), "{err}");
        // 空/空白 host 与非法 host 语法都是用法错误。
        let cli = make(&[]);
        let mut bad_host = cli.clone();
        bad_host.server_host = "   ".to_owned();
        assert!(ClientSettings::from_cli(bad_host, None).is_err());
        let mut bad_host = make(&[]);
        bad_host.server_host = "bad host!!".to_owned();
        assert!(ClientSettings::from_cli(bad_host, None).is_err());
        // IPv6 方括号规范化为裸地址；[::1] 与 ::1 都合法。
        let mut v6 = make(&[]);
        v6.server_host = "[::1]".to_owned();
        let settings = ClientSettings::from_cli(v6, None).expect("bracketed IPv6 host");
        assert_eq!(settings.server_host, "::1");
    }

    #[test]
    fn short_or_overlong_token_is_classified_as_auth_rejected_not_usage() {
        let mut settings = ClientSettings::from_cli(
            match parse_cli(base_args()) {
                CliParseOutcome::Parsed(cli) => cli,
                CliParseOutcome::Printed { text, .. } => panic!("unexpected: {text}"),
            },
            None,
        )
        .expect("settings");
        assert!(settings.token_format_valid());
        settings.token = "short".to_owned();
        assert!(!settings.token_format_valid());
        settings.token = "x".repeat(MAX_TOKEN_BYTES + 1);
        assert!(!settings.token_format_valid());
        settings.token = "x".repeat(MAX_TOKEN_BYTES);
        assert!(settings.token_format_valid());
    }
}
