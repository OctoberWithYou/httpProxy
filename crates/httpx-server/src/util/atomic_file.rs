//! 原子文件写入与读取（`docs/architecture.md` §7.3、`util/atomic_file.rs`）。
//!
//! 写入顺序：父目录不存在则创建 → 同目录临时文件 `<name>.tmp.<pid>.<nanos>` → `write_all` →
//! `sync_all` → `rename(tmp, path)`（Windows 上 Rust std 的 rename 覆盖既有目标）→ 失败清理临时文件。
//! 读取时文件不存在返回 `Ok(None)`，便于 `server.json` 缺失时使用默认值；其它 I/O/UTF-8 错误上报。
//! 本模块是同步小文件 I/O，只用于启动/配置持久化/日志轮转等低频路径，不用于请求热路径。

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 原子文件操作错误：带路径上下文，绝不包含文件内容（可能含令牌/私钥等秘密）。
#[derive(Debug, thiserror::Error)]
pub enum AtomicFileError {
    /// 普通 I/O 失败（带目标路径，仅路径不含内容）。
    #[error("文件操作失败 {path}: {source}")]
    Io {
        /// 出错路径。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: io::Error,
    },
    /// 已读取到字节但不是合法 UTF-8。
    #[error("文件不是合法 UTF-8 {path}")]
    InvalidUtf8 {
        /// 出错路径。
        path: PathBuf,
    },
}

impl AtomicFileError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

fn temp_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(".{file_name}.tmp.{}.{nanos}.{counter}", std::process::id());
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(temp_name),
        _ => PathBuf::from(temp_name),
    }
}

/// 原子写入 `bytes` 到 `path`：先写同目录临时文件并 `sync_all`，再 `rename` 覆盖目标；任何失败都
/// 清理临时文件且不留下半写目标文件。成功返回时主文件已是完整新内容。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AtomicFileError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| AtomicFileError::io(parent, error))?;
        }
    }
    let temp_path = temp_path_for(path);
    let write_result = (|| -> io::Result<()> {
        let mut file = File::create(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(AtomicFileError::io(path, error));
    }
    Ok(())
}

/// 读取 UTF-8 文本文件：不存在返回 `Ok(None)`；其它 I/O 失败或非法 UTF-8 返回错误。
pub fn read_to_string(path: &Path) -> Result<Option<String>, AtomicFileError> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| AtomicFileError::InvalidUtf8 {
                path: path.to_path_buf(),
            }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AtomicFileError::io(path, error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-atomic-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn atomic_write_creates_parent_overwrites_and_leaves_no_temp_files() {
        let dir = temp_dir("basic");
        let path = dir.join("nested").join("server.json");
        atomic_write(&path, b"first\n").expect("first write");
        assert_eq!(
            read_to_string(&path).expect("read").as_deref(),
            Some("first\n")
        );
        atomic_write(&path, b"second payload\n").expect("overwrite");
        assert_eq!(
            read_to_string(&path).expect("read").as_deref(),
            Some("second payload\n")
        );

        let leftovers: Vec<String> = fs::read_dir(path.parent().expect("parent"))
            .expect("list parent")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp."))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary files must be cleaned/renamed: {leftovers:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_missing_returns_none_and_invalid_utf8_returns_error() {
        let dir = temp_dir("missing");
        let missing = dir.join("absent.json");
        assert!(read_to_string(&missing)
            .expect("missing is Ok(None)")
            .is_none());

        let binary = dir.join("binary.dat");
        fs::write(&binary, [0xff, 0xfe, 0x00]).expect("write binary");
        let error = read_to_string(&binary).expect_err("invalid UTF-8 must be reported");
        assert!(matches!(error, AtomicFileError::InvalidUtf8 { .. }));
        let message = error.to_string();
        assert!(message.contains("binary.dat"));
        assert!(!message.contains("0xff"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_write_does_not_replace_existing_file() {
        let dir = temp_dir("failure");
        let path = dir.join("server.json");
        atomic_write(&path, b"valid original\n").expect("seed");
        // 目标同名目录制造 rename 失败（Windows/Linux 均不允许以目录替换已存在文件）。
        let blocked = dir.join("blocked");
        fs::create_dir_all(blocked.join("child")).expect("create blocking directory");
        let error =
            atomic_write(&blocked, b"new bytes").expect_err("rename onto non-empty dir must fail");
        assert!(matches!(error, AtomicFileError::Io { .. }));
        assert!(
            blocked.is_dir() && blocked.join("child").is_dir(),
            "original directory remains intact"
        );
        assert_eq!(
            read_to_string(&path).expect("read").as_deref(),
            Some("valid original\n")
        );
        let temp_left = fs::read_dir(&dir)
            .expect("list")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp."))
            .count();
        assert_eq!(temp_left, 0, "failed write must clean temp file");
        let _ = fs::remove_dir_all(&dir);
    }
}
