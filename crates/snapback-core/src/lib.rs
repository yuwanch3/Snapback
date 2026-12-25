//! Snapback core engine: pure library with zero GUI dependency.
//!
//! Modules:
//! - [`config`]: ignore rules, size limits, debounce timings, retention
//! - [`storage`]: content-addressable blob store (blake3 + zstd + atomic writes)
//! - [`db`]: SQLite migrations and queries
//! - [`watcher`]: notify watcher, ignore filter, smart burst debouncer
//! - [`summary`]: offline plain-language summary generator
//! - [`restore`]: FullProject / OnlyFiles / UndoRun restore and safety backups
//! - [`gc`]: retention pruning and orphan blob sweep
//! - [`engine`]: high-level facade used by the daemon

pub mod config;
pub mod db;
pub mod engine;
pub mod gc;
pub mod git;
pub mod restore;
pub mod storage;
pub mod summary;
pub mod watcher;

pub use config::{resolve_data_dir, EngineConfig, HARD_IGNORED_DIRS};
pub use engine::{
    canonical_project_root, diff_manifests, normalize_client_rel_path, root_key, safe_join, Engine,
};
pub use restore::{BranchMismatchInfo, RestoreOutcome};
pub use storage::BlobStore;

/// Errors produced by the Snapback core engine.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("kesalahan IO: {0}")]
    Io(#[from] std::io::Error),

    #[error("kesalahan database: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("kesalahan penyimpanan: {0}")]
    Storage(String),

    #[error("proyek tidak ditemukan atau belum terdaftar: {0}")]
    ProjectNotFound(String),

    #[error("snapshot tidak ditemukan: {0}")]
    SnapshotNotFound(i64),

    #[error("run tidak ditemukan: {0}")]
    RunNotFound(String),

    #[error("path tidak aman: {0}")]
    UnsafePath(String),

    #[error("operasi tidak valid: {0}")]
    Invalid(String),

    #[error("{0}")]
    FileLocked(String),
}
