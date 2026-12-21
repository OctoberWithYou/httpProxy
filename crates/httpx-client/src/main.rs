//! `httpx-client` 可执行入口（WP-07）：CLI → 脱敏日志 → TLS connector → 信号监听 → 重连主循环 → 退出码。
//!
//! 退出码与日志/信号语义见 [`httpx_client`] 与 `docs/config.md` §6；令牌只以 `CLIENT_HELLO`
//! 载荷发送，永不写入 stdout/stderr、参数错误或任何本地文件。

use std::process::ExitCode;

use httpx_client::{
    init_logging, parse_cli, prepare_connector, run_client_loop, usage_hint,
    wait_for_shutdown_signal, CliParseOutcome, ClientSettings, ENV_TOKEN, EXIT_AUTH_REJECTED,
    EXIT_FATAL, EXIT_USAGE, INSECURE_WARNING,
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = match parse_cli(std::env::args_os()) {
        CliParseOutcome::Parsed(cli) => cli,
        CliParseOutcome::Printed {
            exit_code,
            text,
            stderr,
        } => {
            if stderr {
                eprint!("{text}");
            } else {
                print!("{text}");
            }
            return ExitCode::from(exit_code);
        }
    };

    let env_token = std::env::var(ENV_TOKEN).ok();
    let settings = match ClientSettings::from_cli(cli, env_token) {
        Ok(settings) => settings,
        Err(message) => {
            // 用法错误在日志初始化前输出到 stderr；消息不含令牌值，附用法提示。
            eprintln!("参数错误：{message}\n\n{}", usage_hint());
            return ExitCode::from(EXIT_USAGE);
        }
    };

    // 日志初始化必须在任何运行日志/连接前完成；输出 writer 对令牌做整行脱敏兜底。
    if let Err(err) = init_logging(settings.log_level, &settings.token) {
        eprintln!("日志初始化失败：{err}");
        return ExitCode::from(EXIT_FATAL);
    }
    if settings.insecure {
        warn!("{}", INSECURE_WARNING);
    }

    // 令牌长度不在协议合法范围（16–128 字节）时服务端必然拒绝；直接按“令牌被拒绝”退出 2，
    // 不把这类错误令牌误报为用法错误，也不尝试发送无法编码的 CLIENT_HELLO。
    if !settings.token_format_valid() {
        error!(
            exit_code = EXIT_AUTH_REJECTED,
            "令牌被拒绝：令牌格式无效（长度须为 16-128 字节）"
        );
        return ExitCode::from(EXIT_AUTH_REJECTED);
    }

    let connector = match prepare_connector(&settings) {
        Ok(connector) => connector,
        Err(err) => {
            let exit_code = err.exit_code();
            error!(exit_code, reason = %err.reason(), "初始化失败，客户端退出");
            if exit_code == EXIT_USAGE {
                eprintln!("{}", usage_hint());
            }
            return ExitCode::from(exit_code);
        }
    };

    let shutdown = CancellationToken::new();
    let signal_shutdown = shutdown.clone();
    tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        signal_shutdown.cancel();
    });

    info!(
        version = env!("CARGO_PKG_VERSION"),
        server_host = %settings.server_host,
        server_port = settings.server_port,
        client_id = %settings.client_id,
        log_level = %settings.log_level,
        insecure = settings.insecure,
        "httpx-client 启动"
    );
    let code = run_client_loop(settings, connector, shutdown).await;
    ExitCode::from(code)
}
