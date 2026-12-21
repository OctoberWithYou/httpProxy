//! 二进制级 CLI 契约测试：实际启动 `target/debug/httpx-server.exe` 验证退出码
//! `--help`/`--version` → 0、参数非法 → 2、server.json 非法启动失败 → 1（stderr 有原因）。

use std::fs;
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_httpx-server")
}

#[test]
fn help_and_version_exit_zero_and_invalid_arguments_exit_two() {
    let help = Command::new(binary())
        .arg("--help")
        .output()
        .expect("run --help");
    assert_eq!(
        help.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&help.stderr)
    );
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("httpx-server"), "help stdout={stdout}");
    assert!(
        stdout.contains("--data-dir") && stdout.contains("--admin-port"),
        "help stdout={stdout}"
    );

    let version = Command::new(binary())
        .arg("--version")
        .output()
        .expect("run --version");
    assert_eq!(version.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&version.stdout);
    assert!(
        stdout.contains("httpx-server 0.1.0"),
        "version stdout={stdout}"
    );

    for args in [
        vec!["--admin-port", "0"],
        vec!["--admin-port", "65536"],
        vec!["--admin-bind", "localhost"],
        vec!["--no-such-option"],
        vec!["unexpected-positional"],
    ] {
        let output = Command::new(binary())
            .args(&args)
            .output()
            .expect("run invalid CLI");
        assert_eq!(
            output.status.code(),
            Some(2),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.stderr.is_empty(),
            "invalid args must explain on stderr: {args:?}"
        );
    }
}

#[test]
fn invalid_server_json_makes_startup_exit_one_without_overwriting_config() {
    let dir = std::env::temp_dir().join(format!(
        "httpx-server-cli-invalid-{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&dir).expect("create temp data dir");
    let config_path = dir.join("server.json");
    let invalid = "{\"adminPort\":0}";
    fs::write(&config_path, invalid).expect("seed invalid config");
    let output = Command::new(binary())
        .args([
            "--data-dir",
            dir.to_str().expect("utf8 temp path"),
            "--admin-bind",
            "127.0.0.1",
            "--admin-port",
            "19443",
        ])
        .output()
        .expect("run startup with invalid config");
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("server.json"), "stderr={stderr}");
    assert!(
        !stderr.to_ascii_lowercase().contains("password"),
        "no secrets in error: {stderr}"
    );
    assert_eq!(
        fs::read_to_string(&config_path).expect("config remains"),
        invalid
    );
    let _ = fs::remove_dir_all(&dir);
}
