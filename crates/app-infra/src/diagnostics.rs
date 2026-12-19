//! Bounded, read-only application diagnostics; never part of workspace backups.
use crate::http::redact::redact_text;
use app_rules::error::{Coded, ErrorCode};
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
};

const CAPACITY: usize = 2000;
const MESSAGE_LIMIT: usize = 2048;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogEntry {
    pub id: u64,
    pub at: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

#[derive(Serialize)]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LogSnapshot {
    /// Retained entries in chronological order.
    pub(crate) entries: Vec<LogEntry>,
    /// Pass as `after` to continue reading this app session.
    pub cursor: u64,
    /// Some entries after the requested cursor have already been evicted.
    pub dropped: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum DiagnosticsError {
    #[error("Application logs are unavailable.")]
    Unavailable,
    #[error("Application logging is already configured.")]
    AlreadyConfigured,
}

impl Coded for DiagnosticsError {
    fn code(&self) -> ErrorCode {
        match self {
            DiagnosticsError::Unavailable => ErrorCode::LogsUnavailable,
            DiagnosticsError::AlreadyConfigured => ErrorCode::Internal,
        }
    }
}

#[derive(Default)]
struct Buffer {
    entries: VecDeque<LogEntry>,
    cursor: u64,
}
impl Buffer {
    fn push(&mut self, level: &str, target: &str, message: &str) {
        self.cursor = self.cursor.saturating_add(1);
        self.entries.push_back(LogEntry {
            id: self.cursor,
            at: crate::clock::now().to_rfc3339(),
            level: level.into(),
            target: target.chars().take(128).collect(),
            message: redact_text(message).chars().take(MESSAGE_LIMIT).collect(),
        });
        while self.entries.len() > CAPACITY {
            self.entries.pop_front();
        }
    }
    fn snapshot(&self, after: Option<u64>, limit: usize) -> LogSnapshot {
        let start = match after {
            Some(id) => self.entries.partition_point(|entry| entry.id <= id),
            None => self.entries.len().saturating_sub(limit),
        };
        let entries: Vec<_> = self.entries.range(start..).take(limit).cloned().collect();
        LogSnapshot {
            cursor: entries.last().map_or(self.cursor, |entry| entry.id),
            entries,
            dropped: after.is_some_and(|id| {
                self.entries
                    .front()
                    .is_some_and(|first| id.saturating_add(1) < first.id)
            }),
        }
    }
    /// Plain text a person can attach to a bug report; continuation lines of
    /// multi-line messages are indented so each entry stays distinguishable.
    fn export(&self, about: &str, exported_at: &str) -> String {
        let mut text = format!(
            "{about}\nExported {exported_at} · {} entries\n\n",
            self.entries.len()
        );
        for entry in &self.entries {
            text.push_str(&format!(
                "{} {} [{}] {}\n",
                entry.at,
                entry.level,
                entry.target,
                entry.message.replace('\n', "\n    ")
            ));
        }
        text
    }
}

fn buffer() -> &'static Mutex<Buffer> {
    static BUFFER: OnceLock<Mutex<Buffer>> = OnceLock::new();
    BUFFER.get_or_init(|| Mutex::new(Buffer::default()))
}

pub fn snapshot(after: Option<u64>) -> Result<LogSnapshot, DiagnosticsError> {
    snapshot_page(after, CAPACITY)
}

pub fn snapshot_page(after: Option<u64>, limit: usize) -> Result<LogSnapshot, DiagnosticsError> {
    buffer()
        .lock()
        .map(|buffer| buffer.snapshot(after, limit))
        .map_err(|_| DiagnosticsError::Unavailable)
}

/// The retained, already-redacted log as text; `about` names the app build.
pub fn export_text(about: &str) -> Result<String, DiagnosticsError> {
    buffer()
        .lock()
        .map(|buffer| buffer.export(about, &crate::clock::now().to_rfc3339()))
        .map_err(|_| DiagnosticsError::Unavailable)
}

static LOG_CHANGES: OnceLock<tokio::sync::watch::Sender<()>> = OnceLock::new();

/// Subscribe before taking the first snapshot, so a concurrent write is covered.
pub fn log_changes() -> tokio::sync::watch::Receiver<()> {
    LOG_CHANGES
        .get_or_init(|| tokio::sync::watch::channel(()).0)
        .subscribe()
}

fn write(level: &str, target: &str, message: &str) {
    let message: String = redact_text(message).chars().take(MESSAGE_LIMIT).collect();
    if let Ok(mut buffer) = buffer().lock() {
        buffer.push(level, target, &message);
        if let Some(changes) = LOG_CHANGES.get() {
            let _ = changes.send(());
        }
    }
    use std::io::Write;
    let _ = writeln!(std::io::stderr().lock(), "[{level}] [{target}] {message}");
}

pub fn report(scope: &str, error: &dyn std::fmt::Display) {
    write("ERROR", scope, &error.to_string());
}
pub fn info(scope: &str, message: &str) {
    write("INFO", scope, message);
}

/// Crates whose records the log keeps; dependencies stay out.
const OWN_CRATES: [&str; 12] = [
    "app_core",
    "app_rules",
    "app_infra",
    "app_local",
    "app_school",
    "app_jobs",
    "tool_matrix",
    "tool_vpn",
    "tool_printer",
    "app_ffi",
    "adpt_isct",
    "isct_companion_lib",
];

struct AppLogger;
impl log::Log for AppLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        let root = metadata.target().split("::").next().unwrap_or_default();
        metadata.level() <= log::Level::Info && OWN_CRATES.contains(&root)
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            write(
                record.level().as_str(),
                record.target(),
                &record.args().to_string(),
            );
        }
    }
    fn flush(&self) {}
}

/// Shell startup installs the standard Rust logger; Core reports also work in
/// hosts which already own their logger. No platform handles enter this store.
pub fn initialize() -> Result<(), DiagnosticsError> {
    static LOGGER: AppLogger = AppLogger;
    log::set_logger(&LOGGER).map_err(|_| DiagnosticsError::AlreadyConfigured)?;
    log::set_max_level(log::LevelFilter::Info);
    // Release shells have no visible stderr, so a panic reaches the exported
    // log only through this hook; the previous hook still prints it.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        // `try_lock`: a panic inside `Buffer::push` already holds the buffer.
        if let Ok(mut buffer) = buffer().try_lock() {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("unnamed");
            buffer.push("ERROR", "panic", &format!("thread '{name}' {panic}"));
        }
        previous(panic);
    }));
    info("app", "Application started");
    Ok(())
}

#[cfg(test)]
#[path = "tests/diagnostics.rs"]
mod tests;
