//! `httpx-server` 可执行入口：clap 解析 CLI（`--help`/`--version` 退出 0、参数非法退出 2），
//! 调用 [`httpx_server::bootstrap::run`] 启动服务并等待退出信号；启动/运行致命错误输出 stderr 并以
//! 退出码 1 结束，优雅关闭/正常退出为 0。

use clap::Parser;
use httpx_server::bootstrap;
use httpx_server::Cli;

#[tokio::main]
async fn main() {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let exit_code = error.exit_code();
            let _ = error.print();
            std::process::exit(exit_code);
        }
    };
    if let Err(error) = bootstrap::run(cli).await {
        eprintln!("httpx-server: 启动失败: {error}");
        std::process::exit(1);
    }
}
