//! Engine configuration and hard-ignore rules.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Directories that Snapback never tracks, regardless of `.gitignore`.
pub const HARD_IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".next",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    ".snapback",
    ".snapback-trash",
];

/// Tunable engine parameters. Persisted optionally as `<data_dir>/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EngineConfig {
    /// Quiet period after the last file event before a burst is flushed.
    pub quiet_period_ms: u64,
    /// Hard upper bound so continuous edits never postpone a snapshot forever.
    pub max_wait_ms: u64,
    /// A restore asks for confirmation when a write happened within this window.
    pub active_edit_window_ms: i64,
    /// How long to keep watchers paused after a restore (anti feedback-loop).
    pub restore_pause_ms: u64,
    /// Files larger than this are skipped (default 15 MB).
    pub max_file_size_bytes: u64,
    /// zstd compression level for blobs.
    pub zstd_level: i32,
    /// Delete unlabeled snapshots older than this many days (0 disables).
    pub retention_days: i64,
    /// Soft budget per project before oldest snapshots are pruned (0 disables).
    pub max_project_bytes: u64,
    /// Interval for daemon auto-GC (seconds).
    pub gc_interval_secs: u64,
    /// Whether the daemon runs GC automatically.
    pub auto_gc: bool,
    /// Retry attempts and delay for locked files on restore (Windows).
    pub restore_retries: u32,
    pub restore_retry_delay_ms: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            quiet_period_ms: 2_500,
            max_wait_ms: 10_000,
            active_edit_window_ms: 3_000,
            restore_pause_ms: 300,
            max_file_size_bytes: 15 * 1024 * 1024,
            zstd_level: 3,
            retention_days: 30,
            max_project_bytes: 2 * 1024 * 1024 * 1024,
            gc_interval_secs: 3_600,
            auto_gc: true,
            restore_retries: 3,
            restore_retry_delay_ms: 100,
        }
    }
}

impl EngineConfig {
    /// Load configuration from `<data_dir>/config.json` if present, then apply
    /// optional environment overrides. Invalid files fall back to defaults.
    pub fn load(data_dir: &Path) -> Self {
        let mut config = Self::default();
        let path = data_dir.join("config.json");
        if let Ok(raw) = std::fs::read_to_string(&path) {
            match serde_json::from_str::<EngineConfig>(&raw) {
                Ok(parsed) => config = parsed,
                Err(err) => {
                    tracing::warn!(path = %path.display(), %err, "config.json tidak valid, memakai default");
                }
            }
        }
        if let Ok(value) = std::env::var("SNAPBACK_MAX_FILE_MB") {
            if let Ok(mb) = value.parse::<u64>() {
                config.max_file_size_bytes = mb.saturating_mul(1024 * 1024);
            }
        }
        if let Ok(value) = std::env::var("SNAPBACK_RETENTION_DAYS") {
            if let Ok(days) = value.parse::<i64>() {
                config.retention_days = days;
            }
        }
        if let Ok(value) = std::env::var("SNAPBACK_MAX_PROJECT_MB") {
            if let Ok(mb) = value.parse::<u64>() {
                config.max_project_bytes = mb.saturating_mul(1024 * 1024);
            }
        }
        config
    }

    pub fn quiet_period(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.quiet_period_ms)
    }

    pub fn max_wait(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.max_wait_ms)
    }
}

/// Resolve the Snapback data directory (always outside the project folder).
pub fn resolve_data_dir() -> std::path::PathBuf {
    if let Ok(custom) = std::env::var("SNAPBACK_DATA_DIR") {
        if !custom.trim().is_empty() {
            return std::path::PathBuf::from(custom);
        }
    }
    if let Some(dirs) = directories::ProjectDirs::from("dev", "snapback", "Snapback") {
        return dirs.data_dir().to_path_buf();
    }
    std::env::temp_dir().join("snapback-data")
}
