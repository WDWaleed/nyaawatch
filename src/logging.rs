use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::{EnvFilter, LevelFilter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{Layer, fmt};

/// Environment variable that overrides the file log level (default `info`, D16).
pub const LOG_ENV: &str = "NYAAWATCH_LOG";

/// Daily files, this many are kept (D16).
pub const LOG_FILES_KEPT: usize = 14;

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("cannot create the log file in {path}: {message}")]
    File { path: String, message: String },
    #[error("logging was already set up in this process")]
    AlreadySet,
}

/// Keeps the background writer alive; dropping it flushes the file.
#[must_use = "dropping the guard stops and flushes the log writer"]
pub struct LogGuard {
    _file: WorkerGuard,
}

/// Logs to a daily rolling file in `log_dir`. `console` adds a layer on stderr at that level, which
/// only the CLI uses; the headless tick passes `None` and writes to the file only.
pub fn init(log_dir: &Path, console: Option<LevelFilter>) -> Result<LogGuard, LogError> {
    let file_error = |e: &dyn std::fmt::Display| LogError::File {
        path: log_dir.display().to_string(),
        message: e.to_string(),
    };
    std::fs::create_dir_all(log_dir).map_err(|e| file_error(&e))?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("nyaawatch")
        .filename_suffix("log")
        .max_log_files(LOG_FILES_KEPT)
        .build(log_dir)
        .map_err(|e| file_error(&e))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);

    let filter = EnvFilter::try_from_env(LOG_ENV).unwrap_or_else(|_| EnvFilter::new("info"));
    let file_layer = fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_filter(filter);
    let console_layer = console.map(|level| {
        fmt::layer()
            .with_writer(std::io::stderr)
            .without_time()
            .with_target(false)
            .with_filter(level)
    });

    tracing_subscriber::registry()
        .with(file_layer)
        .with(console_layer)
        .try_init()
        .map_err(|_| LogError::AlreadySet)?;
    Ok(LogGuard { _file: guard })
}
