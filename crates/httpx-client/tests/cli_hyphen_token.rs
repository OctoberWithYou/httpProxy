//! QA-AUTH-C1 二进制级回归（仅本地参数解析，不发起任何网络连接/不绑定端口）：
//! 真实 debug `httpx-client` 可执行文件必须接受文档规定的空格形式 `--token <TOKEN>`，
//! 包括以 `-`/`--` 开头的合法 base64url tunnelToken；未知参数/缺值仍按 R-52 以退出码 4 拒绝。

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_httpx-client");
/// QA-AUTH-C1 真实复现令牌（服务端 base64url 无填充，首字符 `-`）。
const REAL_LEADING_HYPHEN_TOKEN: &str = "-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA";

fn leading_double_dash_token() -> String {
    format!("--{}Z", "Ab0_-".repeat(8))
}

fn run_client(args: &[&str]) -> std::process::Output {
    Command::new(BIN)
        .args(args)
        .env_remove("HTTPPROXY_TUNNEL_TOKEN")
        .output()
        .expect("spawn debug httpx-client")
}

/// 正向解析级证据（不连接）：`--token <leading-hyphen TOKEN>` 通过 clap 解析并进入后续校验，
/// 因故意提供的非法 `--server-host` 在连接前以退出码 4 结束；stderr 是参数校验错误而非 clap
/// 的 `unexpected argument '-C'`，且完整令牌不出现在任何输出中。
#[test]
fn binary_accepts_leading_hyphen_tokens_in_space_form_past_clap() {
    let double_dash = leading_double_dash_token();
    assert_eq!(double_dash.len(), 43);
    let single_dash_medium = format!("-{}", "aB0_-".repeat(4));
    for token in [
        REAL_LEADING_HYPHEN_TOKEN,
        double_dash.as_str(),
        single_dash_medium.as_str(),
        "0123456789abcdef",
    ] {
        let output = run_client(&[
            "--server-host",
            "bad host!!",
            "--server-port",
            "443",
            "--token",
            token,
            "--insecure",
        ]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(4),
            "token={token} stderr={stderr} stdout={stdout}"
        );
        assert!(
            !stderr.contains("unexpected argument"),
            "clap rejected leading-hyphen token in space form: {stderr}"
        );
        assert!(
            !stderr.contains("error:"),
            "token must pass clap; failure must come from host validation: {stderr}"
        );
        assert!(
            stderr.contains("--server-host"),
            "expected host validation usage message: {stderr}"
        );
        assert!(
            !stderr.contains(token) && !stdout.contains(token),
            "token leaked to process output: stderr={stderr} stdout={stdout}"
        );
    }
}

/// 负向边界：`--token --target` 等不得把未知/已知选项悄悄吞成令牌值；未知参数在真实连字符
/// 令牌之后仍退出码 4 并点名该参数；错误文本不回显 token。
#[test]
fn binary_keeps_usage_errors_for_option_like_token_values_and_unknown_arguments() {
    for args in [
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--target",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--target",
            "x",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--schema",
            "x",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--host",
            "x",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--insecure",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            "--server-host",
        ],
        vec![
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
        ],
    ] {
        let output = run_client(&args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(4),
            "args={args:?} stderr={stderr} stdout={stdout}"
        );
        assert!(
            stderr.contains("error:"),
            "clap usage error expected for args={args:?}: {stderr}"
        );
        assert!(
            stdout.is_empty(),
            "usage errors must not write stdout: {stdout}"
        );
    }

    // 未知参数（--target/--schema/--host/--target-host）在真实连字符令牌之后仍退出 4 并点名，
    // 且 clap 错误不回显已解析的连字符令牌。
    for unknown in ["--target", "--schema", "--host", "--target-host"] {
        let output = run_client(&[
            "--server-host",
            "127.0.0.1",
            "--server-port",
            "443",
            "--token",
            REAL_LEADING_HYPHEN_TOKEN,
            unknown,
            "x",
        ]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(4),
            "unknown={unknown} stderr={stderr}"
        );
        assert!(stderr.contains("error:"), "{stderr}");
        assert!(
            stderr.contains(unknown),
            "error should name {unknown}: {stderr}"
        );
        assert!(
            !stderr.contains(REAL_LEADING_HYPHEN_TOKEN),
            "token leaked in clap error: {stderr}"
        );
    }
}
