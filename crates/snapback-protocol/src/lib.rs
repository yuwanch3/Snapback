//! Shared IPC protocol types for Snapback.
//!
//! All clients (CLI, MCP server, Tauri desktop) talk to `snapbackd` using
//! NDJSON-encoded [`DaemonRequest`] / [`DaemonResponse`] messages. Event
//! subscribers receive [`DaemonEvent`] lines after subscribing.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Protocol version reported by `Ping` / `DaemonStatus`.
pub const PROTOCOL_VERSION: u32 = 1;

/// If the watcher observed a write within this window, restore asks for
/// confirmation before stomping on an agent that is probably still streaming.
pub const ACTIVE_EDIT_WINDOW_MS: i64 = 3_000;

fn default_limit() -> usize {
    50
}

fn default_checkpoint_source() -> String {
    "manual".to_string()
}

/// What part of the project a restore should touch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RestoreScope {
    /// Roll the whole project back to the target snapshot.
    FullProject,
    /// Roll back only the listed project-relative files.
    OnlyFiles { rel_paths: Vec<PathBuf> },
    /// Undo only the changes made by one agent run / subagent.
    UndoRun { run_id: String },
}

impl Default for RestoreScope {
    fn default() -> Self {
        RestoreScope::FullProject
    }
}

/// Requests accepted by the Snapback daemon over local IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonRequest {
    Ping,
    /// Subscribe to real-time daemon events. Optionally filtered by project.
    SubscribeEvents {
        #[serde(default)]
        root_path: Option<PathBuf>,
    },
    WatchProject {
        root_path: PathBuf,
    },
    /// Register a project without starting a watcher (used by list/UI).
    EnsureProject {
        root_path: PathBuf,
    },
    UnwatchProject {
        root_path: PathBuf,
    },
    ListProjects,
    CreateCheckpoint {
        root_path: PathBuf,
        #[serde(default = "default_checkpoint_source")]
        source: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        run_id: Option<String>,
    },
    BeginRun {
        root_path: PathBuf,
        #[serde(default)]
        parent_run_id: Option<String>,
        actor: String,
        #[serde(default)]
        task_summary: Option<String>,
    },
    EndRun {
        run_id: String,
    },
    SetActiveAgent {
        root_path: PathBuf,
        #[serde(default)]
        agent_name: Option<String>,
    },
    ListSnapshots {
        root_path: PathBuf,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    /// Mark/unmark a snapshot as permanently saved (protected from GC).
    SetSnapshotPinned {
        root_path: PathBuf,
        snapshot_id: i64,
        pinned: bool,
    },
    /// Set or clear the manual label of an existing snapshot.
    SetSnapshotLabel {
        root_path: PathBuf,
        snapshot_id: i64,
        #[serde(default)]
        label: Option<String>,
    },
    GetSnapshotDiff {
        root_path: PathBuf,
        snapshot_id: i64,
    },
    Restore {
        root_path: PathBuf,
        target_snapshot_id: i64,
        #[serde(default)]
        scope: RestoreScope,
        #[serde(default)]
        force_overwrite_conflicts: bool,
        #[serde(default)]
        ignore_active_edits: bool,
        /// Optional project-relative path filter for `undo_run`: only these
        /// files touched by the run are rolled back.
        #[serde(default)]
        filter_rel_paths: Option<Vec<PathBuf>>,
    },
    ListRuns {
        root_path: PathBuf,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    Gc,
    DaemonStatus,
}

/// Responses returned by the daemon for a single request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DaemonResponse {
    Ok { data: serde_json::Value },
    Conflict { conflicts: Vec<ConflictFile> },
    ActiveEditWarning { last_activity_ms: u64 },
    Err { message: String },
}

impl DaemonResponse {
    pub fn ok<T: Serialize>(data: T) -> Self {
        match serde_json::to_value(data) {
            Ok(value) => DaemonResponse::Ok { data: value },
            Err(err) => DaemonResponse::Err {
                message: format!("gagal serialisasi respons: {err}"),
            },
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        DaemonResponse::Err {
            message: message.into(),
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, DaemonResponse::Ok { .. })
    }
}

/// A project registered in Snapback.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub created_at: i64,
    #[serde(default)]
    pub watched: bool,
    #[serde(default)]
    pub active_agent: Option<String>,
    #[serde(default)]
    pub last_activity_ms: Option<i64>,
    #[serde(default)]
    pub snapshot_count: u64,
    #[serde(default)]
    pub active_runs: u64,
    #[serde(default)]
    pub latest_summary: Option<String>,
}

/// An agent session or subagent run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunInfo {
    pub id: String,
    pub project_id: String,
    pub parent_run_id: Option<String>,
    pub actor: String,
    pub task_summary: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub touched_files: Vec<FileChange>,
    #[serde(default)]
    pub active: bool,
}

/// Whether a file was added, modified or deleted.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    Added,
    Modified,
    Deleted,
}

/// A summary of a single changed file relative to the previous snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileChange {
    pub rel_path: String,
    pub kind: FileChangeKind,
    pub old_size: Option<u64>,
    pub new_size: Option<u64>,
}

/// One full manifest entry stored inside a snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotFileEntry {
    pub rel_path: String,
    pub blob_hash: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub is_executable: bool,
}

/// A complete project snapshot: metadata plus the full file manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub id: i64,
    pub project_id: String,
    pub run_id: Option<String>,
    pub created_at: i64,
    pub source: String,
    pub label: Option<String>,
    pub summary: String,
    pub changed_count: u64,
    pub is_safety_backup: bool,
    /// Permanently saved by the user ("Disimpan"); never pruned by GC.
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub files: Vec<SnapshotFileEntry>,
    #[serde(default)]
    pub changes: Vec<FileChange>,
}

/// A file whose current disk state no longer matches what the undo expects.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConflictFile {
    pub rel_path: String,
    pub current_hash: Option<String>,
    pub expected_hash: Option<String>,
    pub reason: String,
}

/// Result of a successful restore operation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestoreResult {
    pub snapshot_id: i64,
    pub restored_files: Vec<String>,
    pub deleted_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub safety_backup_id: Option<i64>,
    pub post_restore_snapshot_id: Option<i64>,
    pub summary: String,
    pub message_for_ai: String,
}

/// A single file diff inside [`SnapshotDiff`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileDiff {
    pub rel_path: String,
    pub change: FileChangeKind,
    pub is_binary: bool,
    pub diff: String,
    pub old_size: Option<u64>,
    pub new_size: Option<u64>,
}

/// Line diff for every file changed by a snapshot relative to its predecessor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotDiff {
    pub snapshot_id: i64,
    pub previous_snapshot_id: Option<i64>,
    pub files: Vec<FileDiff>,
}

/// Statistics returned by garbage collection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct GcStats {
    pub snapshots_deleted: u64,
    pub blobs_deleted: u64,
    pub bytes_reclaimed: u64,
}

/// Real-time events pushed to subscribed clients.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DaemonEvent {
    SnapshotCreated {
        root_path: String,
        snapshot: Snapshot,
    },
    SnapshotUpdated {
        root_path: String,
        snapshot: Snapshot,
    },
    RunStarted {
        root_path: String,
        run: RunInfo,
    },
    RunEnded {
        root_path: String,
        run: RunInfo,
    },
    RestoreCompleted {
        root_path: String,
        result: RestoreResult,
    },
    WatcherError {
        root_path: String,
        message: String,
    },
    ProjectsChanged {
        projects: Vec<ProjectInfo>,
    },
}

impl DaemonEvent {
    pub fn root_path(&self) -> Option<&str> {
        match self {
            DaemonEvent::SnapshotCreated { root_path, .. }
            | DaemonEvent::SnapshotUpdated { root_path, .. }
            | DaemonEvent::RunStarted { root_path, .. }
            | DaemonEvent::RunEnded { root_path, .. }
            | DaemonEvent::RestoreCompleted { root_path, .. }
            | DaemonEvent::WatcherError { root_path, .. } => Some(root_path.as_str()),
            DaemonEvent::ProjectsChanged { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_scope_roundtrip() {
        let scope = RestoreScope::OnlyFiles {
            rel_paths: vec![PathBuf::from("src/main.rs")],
        };
        let json = serde_json::to_string(&scope).unwrap();
        let back: RestoreScope = serde_json::from_str(&json).unwrap();
        assert_eq!(scope, back);
    }

    #[test]
    fn request_tagging_allows_defaults() {
        let json = r#"{"type":"restore","root_path":"C:/proj","target_snapshot_id":3}"#;
        let req: DaemonRequest = serde_json::from_str(json).unwrap();
        match req {
            DaemonRequest::Restore {
                scope,
                force_overwrite_conflicts,
                ignore_active_edits,
                ..
            } => {
                assert_eq!(scope, RestoreScope::FullProject);
                assert!(!force_overwrite_conflicts);
                assert!(!ignore_active_edits);
            }
            _ => panic!("wrong variant"),
        }
    }
}
