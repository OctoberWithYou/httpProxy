//! 通用工具模块；WP-08 提供原子文件写/读 [`atomic_file`]。

pub mod atomic_file;

pub use atomic_file::{atomic_write, read_to_string, AtomicFileError};
