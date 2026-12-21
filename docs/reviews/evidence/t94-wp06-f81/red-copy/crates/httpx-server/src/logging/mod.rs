//! 日志模块（WP-08、architecture §10.4）：级别语义、脱敏兜底、内存环形缓冲 + JSONL 文件存储/查询、
//! 轮转与保留期清理，以及带 reload Handle 的 tracing subscriber 装配。

pub mod file;
pub mod layer;
pub mod level;
pub mod redact;
pub mod store;
pub mod subscriber;

pub use file::{
    cleanup_rotated_logs, log_files_chronological, LogFileWriter, LogRotationConfig,
    DEFAULT_LOG_RETENTION_DAYS, DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_ROTATED_FILES,
    LOG_CHANNEL_CAPACITY, LOG_FILE_NAME,
};
pub use layer::JsonlFileLayer;
pub use level::LogLevel;
pub use redact::redact_sensitive;
pub use store::{
    LogQuery, LogQueryError, LogQueryResult, LogRecord, LogStore, DEFAULT_LOG_BUFFER_CAPACITY,
    LOG_LIMIT_DEFAULT, LOG_LIMIT_MAX,
};
pub use subscriber::{
    build_subscriber, init_logging, init_logging_with_writer, LevelReloadHandle, LogLevelHandle,
    LoggingError,
};
