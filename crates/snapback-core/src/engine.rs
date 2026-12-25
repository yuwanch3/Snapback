//! High-level engine tying together database, blob store, watcher scan and
//! restore logic. The daemon owns exactly one `Engine`.

use crate::config::EngineConfig;
use crate::db::{now_ms, Db};
use crate::git::{self, BranchObservation, PendingBranchEvent};
use crate::restore::{self, RestoreOutcome};
use crate::storage::BlobStore;
use crate::summary::generate_summary;
use crate::watcher::{is_executable_metadata, scan_project_with};
use crate::{gc, CoreError};
use snapback_protocol::{
    BranchEvent, FileChange, FileChangeKind, FileDiff, GcStats, GitStatus, ProjectInfo,
    RestoreResult, RestoreScope, RunInfo, Snapshot, SnapshotDiff, SnapshotFileEntry,
    SnapshotPurgeResult,
};
use similar::TextDiff;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum characters of a text diff returned to clients.
const MAX_DIFF_BYTES: usize = 256 * 1024;

/// Remove the Windows verbatim prefix (`\\?\`) produced by `canonicalize` so
/// paths stay human-friendly and consistent with watcher paths.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Canonicalize an existing project directory.
pub fn canonical_project_root(root: &Path) -> Result<PathBuf, CoreError> {
    let canon = fs::canonicalize(root).map_err(|err| {
        CoreError::Invalid(format!(
            "folder proyek tidak dapat diakses ({}): {err}",
            root.display()
        ))
    })?;
    if !canon.is_dir() {
        return Err(CoreError::Invalid(format!(
            "path proyek bukan folder: {}",
            root.display()
        )));
    }
    Ok(strip_verbatim(canon))
}

/// Stable lookup key for a project root (canonical when possible).
pub fn root_key(root: &Path) -> String {
    match fs::canonicalize(root) {
        Ok(path) => strip_verbatim(path).to_string_lossy().into_owned(),
        Err(_) => {
            let absolute = if root.is_absolute() {
                root.to_path_buf()
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(root))
                    .unwrap_or_else(|_| root.to_path_buf())
            };
            absolute.to_string_lossy().into_owned()
        }
    }
}

/// Validate and join a project-relative path. Rejects absolute paths, `..`,
/// prefixes and any component that could escape `root`.
pub fn safe_join(root: &Path, rel_path: &str) -> Result<PathBuf, CoreError> {
    if rel_path.trim().is_empty() {
        return Err(CoreError::UnsafePath("path relatif kosong".into()));
    }
    if rel_path.contains('\0') {
        return Err(CoreError::UnsafePath(rel_path.to_string()));
    }
    let mut out = root.to_path_buf();
    let mut count = 0usize;
    for component in Path::new(rel_path).components() {
        match component {
            std::path::Component::Normal(part) => {
                out.push(part);
                count += 1;
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => {
                return Err(CoreError::UnsafePath(rel_path.to_string()));
            }
        }
    }
    if count == 0 {
        return Err(CoreError::UnsafePath(rel_path.to_string()));
    }
    Ok(out)
}

/// Normalize a client-supplied relative path to forward-slash form, rejecting
/// unsafe components.
pub fn normalize_client_rel_path(rel: &str) -> Result<String, CoreError> {
    let path = Path::new(rel);
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
            std::path::Component::CurDir => {}
            _ => return Err(CoreError::UnsafePath(rel.to_string())),
        }
    }
    if parts.is_empty() {
        return Err(CoreError::UnsafePath(rel.to_string()));
    }
    Ok(parts.join("/"))
}

/// Compute the diff between two snapshot manifests.
pub fn diff_manifests(old: &[SnapshotFileEntry], new: &[SnapshotFileEntry]) -> Vec<FileChange> {
    let old_map: BTreeMap<&str, &SnapshotFileEntry> = old
        .iter()
        .map(|entry| (entry.rel_path.as_str(), entry))
        .collect();
    let new_map: BTreeMap<&str, &SnapshotFileEntry> = new
        .iter()
        .map(|entry| (entry.rel_path.as_str(), entry))
        .collect();
    let keys: BTreeSet<&str> = old_map.keys().chain(new_map.keys()).copied().collect();

    let mut changes = Vec::new();
    for key in keys {
        match (old_map.get(key), new_map.get(key)) {
            (None, Some(new_entry)) => changes.push(FileChange {
                rel_path: key.to_string(),
                kind: FileChangeKind::Added,
                old_size: None,
                new_size: Some(new_entry.size_bytes),
            }),
            (Some(old_entry), None) => changes.push(FileChange {
                rel_path: key.to_string(),
                kind: FileChangeKind::Deleted,
                old_size: Some(old_entry.size_bytes),
                new_size: None,
            }),
            (Some(old_entry), Some(new_entry))
                if old_entry.blob_hash != new_entry.blob_hash
                    || old_entry.is_executable != new_entry.is_executable =>
            {
                changes.push(FileChange {
                    rel_path: key.to_string(),
                    kind: FileChangeKind::Modified,
                    old_size: Some(old_entry.size_bytes),
                    new_size: Some(new_entry.size_bytes),
                })
            }
            _ => {}
        }
    }
    changes
}

pub struct Engine {
    pub(crate) data_dir: PathBuf,
    pub(crate) db: Db,
    pub(crate) config: EngineConfig,
}

impl Engine {
    /// Open the engine at `data_dir`, loading `config.json` if present.
    pub fn open(data_dir: impl AsRef<Path>) -> Result<Self, CoreError> {
        let data_dir = data_dir.as_ref().to_path_buf();
        let config = EngineConfig::load(&data_dir);
        Self::open_with_config(data_dir, config)
    }

    pub fn open_with_config(
        data_dir: impl AsRef<Path>,
        config: EngineConfig,
    ) -> Result<Self, CoreError> {
        let data_dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&data_dir)?;
        fs::create_dir_all(data_dir.join("projects"))?;
        fs::create_dir_all(data_dir.join("trash"))?;
        let db = Db::open(&data_dir.join("snapback.db"))?;
        Ok(Self {
            data_dir,
            db,
            config,
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut EngineConfig {
        &mut self.config
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub(crate) fn blob_store(&self, project_id: &str) -> Result<BlobStore, CoreError> {
        let root = self
            .data_dir
            .join("projects")
            .join(project_id)
            .join("blobs");
        BlobStore::new(root, self.config.zstd_level)
    }

    // ------------------------------------------------------------------ projects

    /// Register (or fetch) a project. `root` must be an existing directory.
    pub fn ensure_project(&mut self, root: &Path) -> Result<ProjectInfo, CoreError> {
        let canonical = canonical_project_root(root)?;
        let key = canonical.to_string_lossy().into_owned();
        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| key.clone());
        let project = self.db.upsert_project(&key, &name)?;
        self.hydrate_project(project)
    }

    /// Resolve an already registered project without requiring it to exist on disk.
    pub fn resolve_project(&self, root: &Path) -> Result<ProjectInfo, CoreError> {
        let key = root_key(root);
        let project = self
            .db
            .get_project(&key)?
            .ok_or_else(|| CoreError::ProjectNotFound(key.clone()))?;
        self.hydrate_project(project)
    }

    fn hydrate_project(&self, mut project: ProjectInfo) -> Result<ProjectInfo, CoreError> {
        project.snapshot_count = self.db.snapshot_count(&project.id)?;
        project.active_runs = self.db.active_run_count(&project.id)?;
        if let Some(latest) = self.db.latest_snapshot(&project.id)? {
            project.latest_summary = Some(latest.summary);
        }
        Ok(project)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectInfo>, CoreError> {
        self.list_projects_with_deleted(false)
    }

    pub fn list_projects_with_deleted(
        &self,
        include_deleted: bool,
    ) -> Result<Vec<ProjectInfo>, CoreError> {
        let projects = self.db.list_projects_with_deleted(include_deleted)?;
        let mut out = Vec::with_capacity(projects.len());
        for project in projects {
            out.push(self.hydrate_project(project)?);
        }
        Ok(out)
    }

    pub fn project_by_id(&self, id: &str) -> Result<Option<ProjectInfo>, CoreError> {
        match self.db.get_project_by_id(id)? {
            Some(project) => Ok(Some(self.hydrate_project(project)?)),
            None => Ok(None),
        }
    }

    /// Remove a project from Snapback. Soft removal keeps its history in the
    /// trash; permanent removal also drops stored snapshots/blobs. The user's
    /// project folder is never deleted.
    pub fn remove_project(
        &mut self,
        root: &Path,
        permanent: bool,
    ) -> Result<ProjectInfo, CoreError> {
        let key = root_key(root);
        let project = self
            .db
            .remove_project(&key, permanent)?
            .ok_or_else(|| CoreError::ProjectNotFound(key.clone()))?;
        if permanent {
            let project_dir = self.data_dir.join("projects").join(&project.id);
            let _ = fs::remove_dir_all(project_dir);
            let _ = fs::remove_dir_all(self.data_dir.join("trash").join(&project.id));
        }
        Ok(project)
    }

    /// Recover a project that was removed from Snapback (soft delete).
    pub fn restore_project(&mut self, root: &Path) -> Result<ProjectInfo, CoreError> {
        let key = root_key(root);
        let project = self
            .db
            .restore_project(&key)?
            .ok_or_else(|| CoreError::ProjectNotFound(key.clone()))?;
        self.hydrate_project(project)
    }

    /// Opt a project in/out of watching hidden files and folders (`.git`,
    /// `.github`, `.vscode`, ...). Off by default.
    pub fn set_watch_hidden(
        &mut self,
        root: &Path,
        enabled: bool,
    ) -> Result<ProjectInfo, CoreError> {
        let project = self.resolve_project(root)?;
        if !self.db.set_project_watch_hidden(&project.id, enabled)? {
            return Err(CoreError::ProjectNotFound(project.root_path));
        }
        let updated = self
            .db
            .get_project_by_id(&project.id)?
            .ok_or_else(|| CoreError::ProjectNotFound(project.root_path.clone()))?;
        self.hydrate_project(updated)
    }

    // ------------------------------------------------------------------ snapshots

    fn build_manifest(
        &self,
        blobs: &BlobStore,
        root: &Path,
        include_hidden: bool,
    ) -> Result<Vec<SnapshotFileEntry>, CoreError> {
        let scanned = scan_project_with(root, &self.config, include_hidden)?;
        let mut entries = Vec::with_capacity(scanned.len());
        for file in scanned {
            // Re-check that the entry is still a regular file and not a symlink.
            let Ok(meta) = fs::symlink_metadata(&file.abs_path) else {
                continue;
            };
            if !meta.is_file() || meta.file_type().is_symlink() {
                continue;
            }
            let data = match fs::read(&file.abs_path) {
                Ok(data) => data,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => {
                    tracing::warn!(%err, path = %file.rel_path, "gagal membaca file saat snapshot, dilewati");
                    continue;
                }
            };
            let size_bytes = data.len() as u64;
            let hash = blobs.put(&data)?;
            entries.push(SnapshotFileEntry {
                rel_path: file.rel_path,
                blob_hash: hash,
                size_bytes,
                is_executable: file.is_executable || is_executable_metadata(&meta) && cfg!(unix),
            });
        }
        entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        Ok(entries)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_snapshot(
        &mut self,
        project_id: &str,
        root: &Path,
        source: &str,
        label: Option<&str>,
        run_id: Option<&str>,
        is_safety_backup: bool,
        force: bool,
        summary_override: Option<&str>,
    ) -> Result<Option<Snapshot>, CoreError> {
        let blobs = self.blob_store(project_id)?;
        let include_hidden = self
            .db
            .get_project_by_id(project_id)?
            .map(|project| project.watch_hidden)
            .unwrap_or(false);
        let manifest = self.build_manifest(&blobs, root, include_hidden)?;
        let previous = self.db.latest_snapshot(project_id)?;
        let previous_files = previous
            .as_ref()
            .map(|s| s.files.as_slice())
            .unwrap_or(&[]);
        let changes = diff_manifests(previous_files, &manifest);

        if !force && previous.is_some() && changes.is_empty() {
            return Ok(None);
        }

        let summary = match summary_override {
            Some(text) => text.to_string(),
            None => generate_summary(&changes),
        };
        let (git_branch, git_head) = match git::snapshot_ref(root) {
            Some((branch, head)) => (branch, head),
            None => (None, None),
        };
        let created = self.db.insert_snapshot(
            project_id,
            run_id,
            now_ms(),
            source,
            label,
            &summary,
            changes.len() as u64,
            is_safety_backup,
            &manifest,
            git_branch.as_deref(),
            git_head.as_deref(),
        )?;
        let mut snapshot = created;
        snapshot.changes = changes;
        Ok(Some(snapshot))
    }

    /// Explicit checkpoint (CLI / MCP / manual). Always recorded, even when
    /// the manifest is unchanged, so labeled markers are never lost.
    pub fn create_checkpoint(
        &mut self,
        root: &Path,
        source: &str,
        label: Option<&str>,
        run_id: Option<&str>,
    ) -> Result<Snapshot, CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        if let Some(rid) = run_id {
            let run = self
                .db
                .get_run(rid)?
                .ok_or_else(|| CoreError::RunNotFound(rid.to_string()))?;
            if run.project_id != project.id {
                return Err(CoreError::Invalid(format!(
                    "run {rid} bukan milik proyek {}",
                    project.name
                )));
            }
        }
        let clean_label = label.map(str::trim).filter(|s| !s.is_empty());
        let source = if source.trim().is_empty() {
            "manual"
        } else {
            source.trim()
        };
        self.create_snapshot(
            &project.id,
            &canonical,
            source,
            clean_label,
            run_id,
            false,
            true,
            None,
        )?
        .ok_or_else(|| CoreError::Invalid("snapshot tidak terbentuk".into()))
    }

    /// Watcher-driven checkpoint: skips when nothing changed and tags the
    /// snapshot with the active run when exactly one run is in flight.
    pub fn create_watcher_checkpoint(&mut self, project_id: &str) -> Result<Option<Snapshot>, CoreError> {
        let Some(project) = self.db.get_project_by_id(project_id)? else {
            return Ok(None);
        };
        let root = PathBuf::from(&project.root_path);
        if !root.is_dir() {
            return Ok(None);
        }
        let active = self.db.list_active_runs(project_id)?;
        let run_id = if active.len() == 1 {
            Some(active[0].id.clone())
        } else {
            None
        };

        let blobs = self.blob_store(project_id)?;
        let manifest = self.build_manifest(&blobs, &root, project.watch_hidden)?;
        let previous = self.db.latest_snapshot(project_id)?;
        let previous_files = previous.as_ref().map(|s| s.files.as_slice()).unwrap_or(&[]);
        let changes = diff_manifests(previous_files, &manifest);
        if previous.is_some() && changes.is_empty() {
            return Ok(None);
        }
        let summary = generate_summary(&changes);
        let (git_branch, git_head) = match git::snapshot_ref(&root) {
            Some((branch, head)) => (branch, head),
            None => (None, None),
        };
        let mut snapshot = self.db.insert_snapshot(
            project_id,
            run_id.as_deref(),
            now_ms(),
            "watcher",
            None,
            &summary,
            changes.len() as u64,
            false,
            &manifest,
            git_branch.as_deref(),
            git_head.as_deref(),
        )?;
        snapshot.changes = changes;
        Ok(Some(snapshot))
    }

    /// Snapshots newest-first with computed per-file changes.
    pub fn list_snapshots(&self, root: &Path, limit: usize) -> Result<Vec<Snapshot>, CoreError> {
        let project = self.resolve_project(root)?;
        let mut all = self.db.list_snapshots(&project.id, 0)?;
        all.reverse(); // oldest -> newest
        let mut prev_files: Vec<SnapshotFileEntry> = Vec::new();
        for snapshot in all.iter_mut() {
            snapshot.changes = diff_manifests(&prev_files, &snapshot.files);
            prev_files = snapshot.files.clone();
        }
        all.reverse(); // newest -> oldest
        if limit > 0 && all.len() > limit {
            all.truncate(limit);
        }
        Ok(all)
    }

    pub fn list_snapshots_by_project(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let Some(project) = self.db.get_project_by_id(project_id)? else {
            return Ok(Vec::new());
        };
        self.list_snapshots(Path::new(&project.root_path), limit)
    }

    /// Reload one snapshot with its computed per-file changes.
    fn snapshot_with_changes(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<Snapshot, CoreError> {
        let mut snapshot = self
            .db
            .get_snapshot(project_id, snapshot_id)?
            .ok_or(CoreError::SnapshotNotFound(snapshot_id))?;
        let previous = self
            .db
            .previous_snapshot(project_id, snapshot.created_at, snapshot.id)?;
        let previous_files = previous
            .as_ref()
            .map(|s| s.files.as_slice())
            .unwrap_or(&[]);
        snapshot.changes = diff_manifests(previous_files, &snapshot.files);
        Ok(snapshot)
    }

    /// Permanently save or un-save a snapshot (favorite/pin). Pinned snapshots
    /// are never pruned by GC, regardless of age, budget or label.
    pub fn set_snapshot_pinned(
        &mut self,
        root: &Path,
        snapshot_id: i64,
        pinned: bool,
    ) -> Result<Snapshot, CoreError> {
        let project = self.resolve_project(root)?;
        if !self.db.set_snapshot_pinned(&project.id, snapshot_id, pinned)? {
            return Err(CoreError::SnapshotNotFound(snapshot_id));
        }
        self.snapshot_with_changes(&project.id, snapshot_id)
    }

    /// Set, replace or clear the manual label of an existing snapshot.
    /// Empty/whitespace labels are stored as `None`.
    pub fn set_snapshot_label(
        &mut self,
        root: &Path,
        snapshot_id: i64,
        label: Option<&str>,
    ) -> Result<Snapshot, CoreError> {
        let project = self.resolve_project(root)?;
        let clean = label.map(str::trim).filter(|text| !text.is_empty());
        if !self.db.set_snapshot_label(&project.id, snapshot_id, clean)? {
            return Err(CoreError::SnapshotNotFound(snapshot_id));
        }
        self.snapshot_with_changes(&project.id, snapshot_id)
    }

    /// Move a snapshot to Snapback's trash. The snapshot disappears from the
    /// normal timeline but remains recoverable.
    pub fn trash_snapshot(
        &mut self,
        root: &Path,
        snapshot_id: i64,
    ) -> Result<Snapshot, CoreError> {
        let project = self.resolve_project(root)?;
        if !self.db.trash_snapshot(&project.id, snapshot_id)? {
            return Err(CoreError::SnapshotNotFound(snapshot_id));
        }
        self.snapshot_any_with_changes(&project.id, snapshot_id)
    }

    pub fn list_trashed_snapshots(
        &self,
        root: &Path,
        limit: usize,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let project = self.resolve_project(root)?;
        let mut snaps = self.db.list_trashed_snapshots(&project.id, limit)?;
        for snap in snaps.iter_mut() {
            let previous = self
                .db
                .previous_snapshot(&project.id, snap.created_at, snap.id)?;
            let previous_files = previous
                .as_ref()
                .map(|s| s.files.as_slice())
                .unwrap_or(&[]);
            snap.changes = diff_manifests(previous_files, &snap.files);
        }
        Ok(snaps)
    }

    pub fn restore_trashed_snapshot(
        &mut self,
        root: &Path,
        snapshot_id: i64,
    ) -> Result<Snapshot, CoreError> {
        let project = self.resolve_project(root)?;
        if !self.db.restore_trashed_snapshot(&project.id, snapshot_id)? {
            return Err(CoreError::Invalid(format!(
                "snapshot #{snapshot_id} tidak ada di sampah"
            )));
        }
        self.snapshot_any_with_changes(&project.id, snapshot_id)
    }

    /// Permanently delete a trashed snapshot and immediately sweep blobs that
    /// are no longer referenced by any remaining snapshot (including trash).
    pub fn purge_snapshot(
        &mut self,
        root: &Path,
        snapshot_id: i64,
    ) -> Result<SnapshotPurgeResult, CoreError> {
        let project = self.resolve_project(root)?;
        if self.db.get_snapshot_any(&project.id, snapshot_id)?.is_none() {
            return Err(CoreError::SnapshotNotFound(snapshot_id));
        }
        if !self.db.purge_snapshot(&project.id, snapshot_id)? {
            return Err(CoreError::SnapshotNotFound(snapshot_id));
        }
        let (blobs_deleted, bytes_reclaimed) =
            gc::cleanup_orphan_blobs(self, Some(&project.id))?;
        Ok(SnapshotPurgeResult {
            snapshot_id,
            blobs_deleted,
            bytes_reclaimed,
        })
    }

    fn snapshot_any_with_changes(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<Snapshot, CoreError> {
        let mut snapshot = self
            .db
            .get_snapshot_any(project_id, snapshot_id)?
            .ok_or(CoreError::SnapshotNotFound(snapshot_id))?;
        let previous = self
            .db
            .previous_snapshot(project_id, snapshot.created_at, snapshot.id)?;
        let previous_files = previous
            .as_ref()
            .map(|s| s.files.as_slice())
            .unwrap_or(&[]);
        snapshot.changes = diff_manifests(previous_files, &snapshot.files);
        Ok(snapshot)
    }

    /// Human-readable line diff of every file changed by `snapshot_id`
    /// relative to its predecessor.
    pub fn get_snapshot_diff(
        &self,
        root: &Path,
        snapshot_id: i64,
    ) -> Result<SnapshotDiff, CoreError> {
        let project = self.resolve_project(root)?;
        let target = self
            .db
            .get_snapshot(&project.id, snapshot_id)?
            .ok_or(CoreError::SnapshotNotFound(snapshot_id))?;
        let previous = self
            .db
            .previous_snapshot(&project.id, target.created_at, target.id)?;
        let previous_files = previous
            .as_ref()
            .map(|s| s.files.as_slice())
            .unwrap_or(&[]);
        let changes = diff_manifests(previous_files, &target.files);
        let old_map: BTreeMap<&str, &SnapshotFileEntry> = previous_files
            .iter()
            .map(|e| (e.rel_path.as_str(), e))
            .collect();
        let new_map: BTreeMap<&str, &SnapshotFileEntry> = target
            .files
            .iter()
            .map(|e| (e.rel_path.as_str(), e))
            .collect();
        let blobs = self.blob_store(&project.id)?;

        let mut files = Vec::with_capacity(changes.len());
        for change in changes {
            let old_entry = old_map.get(change.rel_path.as_str()).copied();
            let new_entry = new_map.get(change.rel_path.as_str()).copied();
            let old_bytes = match old_entry {
                Some(entry) => blobs.get(&entry.blob_hash)?,
                None => Vec::new(),
            };
            let new_bytes = match new_entry {
                Some(entry) => blobs.get(&entry.blob_hash)?,
                None => Vec::new(),
            };
            let is_binary = is_binary_bytes(&old_bytes) || is_binary_bytes(&new_bytes);
            let diff = if is_binary {
                "Binary file changed".to_string()
            } else if change.kind == FileChangeKind::Modified
                && old_entry.map(|e| e.blob_hash.as_str())
                    == new_entry.map(|e| e.blob_hash.as_str())
            {
                "(mode executable berubah)".to_string()
            } else {
                text_unified_diff(&change.rel_path, &old_bytes, &new_bytes)
            };
            files.push(FileDiff {
                rel_path: change.rel_path,
                change: change.kind,
                is_binary,
                diff,
                old_size: change.old_size,
                new_size: change.new_size,
            });
        }
        Ok(SnapshotDiff {
            snapshot_id: target.id,
            previous_snapshot_id: previous.as_ref().map(|s| s.id),
            files,
        })
    }

    // ------------------------------------------------------------------ runs

    pub fn begin_run(
        &mut self,
        root: &Path,
        parent_run_id: Option<String>,
        actor: &str,
        task_summary: Option<String>,
    ) -> Result<RunInfo, CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        let actor = actor.trim();
        if actor.is_empty() {
            return Err(CoreError::Invalid("actor tidak boleh kosong".into()));
        }
        if let Some(parent) = &parent_run_id {
            let parent_run = self
                .db
                .get_run(parent)?
                .ok_or_else(|| CoreError::RunNotFound(parent.clone()))?;
            if parent_run.project_id != project.id {
                return Err(CoreError::Invalid(format!(
                    "run induk {parent} bukan milik proyek {}",
                    project.name
                )));
            }
        }
        let run = self.db.insert_run(
            &project.id,
            parent_run_id.as_deref(),
            actor,
            task_summary.as_deref(),
            now_ms(),
        )?;
        // Baseline snapshot taken immediately so UndoRun can diff before/after.
        if let Err(err) = self.create_snapshot(
            &project.id,
            &canonical,
            "run-start",
            None,
            Some(&run.id),
            false,
            true,
            None,
        ) {
            let _ = self.db.end_run(&run.id, now_ms());
            return Err(err);
        }
        Ok(run)
    }

    pub fn end_run(&mut self, run_id: &str) -> Result<(RunInfo, Option<Snapshot>), CoreError> {
        let run = self
            .db
            .get_run(run_id)?
            .ok_or_else(|| CoreError::RunNotFound(run_id.to_string()))?;
        if run.ended_at.is_some() {
            return Err(CoreError::Invalid(format!("run {run_id} sudah berakhir")));
        }
        let project = self
            .db
            .get_project_by_id(&run.project_id)?
            .ok_or_else(|| CoreError::ProjectNotFound(run.project_id.clone()))?;
        let canonical = PathBuf::from(&project.root_path);
        let snapshot = self.create_snapshot(
            &project.id,
            &canonical,
            "run-end",
            None,
            Some(run_id),
            false,
            true,
            None,
        )?;
        let mut finished = self.db.end_run(run_id, now_ms())?;
        finished.touched_files = self.run_touched_files(&project.id, &finished)?;
        finished.active = false;
        Ok((finished, snapshot))
    }

    /// Files touched by a run: diff between its baseline and its latest state.
    pub fn run_touched_files(
        &self,
        project_id: &str,
        run: &RunInfo,
    ) -> Result<Vec<FileChange>, CoreError> {
        let snaps = self.db.snapshots_for_run(&run.id)?;
        let Some(baseline) = snaps.first() else {
            return Ok(Vec::new());
        };
        let after = if run.ended_at.is_some() {
            snaps.last().cloned().unwrap_or_else(|| baseline.clone())
        } else {
            self.db
                .latest_snapshot(project_id)?
                .unwrap_or_else(|| baseline.clone())
        };
        Ok(diff_manifests(&baseline.files, &after.files))
    }

    pub fn list_runs(&self, root: &Path, limit: usize) -> Result<Vec<RunInfo>, CoreError> {
        let project = self.resolve_project(root)?;
        let mut runs = self.db.list_runs(&project.id, limit)?;
        for run in runs.iter_mut() {
            run.active = run.ended_at.is_none();
            run.touched_files = self.run_touched_files(&project.id, run)?;
        }
        Ok(runs)
    }

    // ------------------------------------------------------------------ git branches

    /// Current Git branch state. Registers the project if needed so branch
    /// events can be attributed to it.
    pub fn list_branches(&mut self, root: &Path) -> Result<GitStatus, CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        Ok(git::status(&canonical))
    }

    pub fn create_branch(
        &mut self,
        root: &Path,
        name: &str,
        switch: bool,
    ) -> Result<(GitStatus, Vec<BranchEvent>), CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        let before = git::status(&canonical);
        let after = git::create_branch(&canonical, name, switch)?;
        let events = self.record_branch_observation_diff(&project.id, &before, &after, "snapback")?;
        Ok((after, events))
    }

    pub fn switch_branch(
        &mut self,
        root: &Path,
        name: &str,
    ) -> Result<(GitStatus, Vec<BranchEvent>), CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        let before = git::status(&canonical);
        let after = git::switch_branch(&canonical, name)?;
        let events = self.record_branch_observation_diff(&project.id, &before, &after, "snapback")?;
        Ok((after, events))
    }

    pub fn delete_branch(
        &mut self,
        root: &Path,
        name: &str,
    ) -> Result<(GitStatus, Vec<BranchEvent>), CoreError> {
        let project = self.ensure_project(root)?;
        let canonical = PathBuf::from(&project.root_path);
        let before = git::status(&canonical);
        let after = git::delete_branch(&canonical, name)?;
        let events = self.record_branch_observation_diff(&project.id, &before, &after, "snapback")?;
        Ok((after, events))
    }

    pub fn list_branch_events(
        &self,
        root: &Path,
        limit: usize,
    ) -> Result<Vec<BranchEvent>, CoreError> {
        let project = self.resolve_project(root)?;
        self.db.list_branch_events(&project.id, limit)
    }

    pub(crate) fn record_branch_observation_diff(
        &mut self,
        project_id: &str,
        before: &GitStatus,
        after: &GitStatus,
        source: &str,
    ) -> Result<Vec<BranchEvent>, CoreError> {
        let before_obs = BranchObservation::from_status(before);
        let after_obs = BranchObservation::from_status(after);
        let pending = git::diff_observations(Some(&before_obs), &after_obs);
        self.record_branch_events(project_id, &pending, source)
    }

    /// Persist detected branch-only actions, attributing them to the single
    /// active run when one is in flight.
    pub fn record_branch_events(
        &mut self,
        project_id: &str,
        pending: &[PendingBranchEvent],
        source: &str,
    ) -> Result<Vec<BranchEvent>, CoreError> {
        if pending.is_empty() {
            return Ok(Vec::new());
        }
        let active = self.db.list_active_runs(project_id)?;
        let run_id = if active.len() == 1 {
            Some(active[0].id.as_str())
        } else {
            None
        };
        let mut recorded = Vec::with_capacity(pending.len());
        for item in pending {
            let event = self.db.insert_branch_event(
                project_id,
                run_id,
                now_ms(),
                item.kind,
                &item.branch,
                item.previous_branch.as_deref(),
                source,
                &item.summary,
            )?;
            recorded.push(event);
        }
        Ok(recorded)
    }

    /// Record branch events detected by the background monitor. Returns the
    /// pending events unrecorded if the project vanished.
    pub fn record_observed_branch_change(
        &mut self,
        project_id: &str,
        previous: &BranchObservation,
        current: &BranchObservation,
        source: &str,
    ) -> Result<Vec<BranchEvent>, CoreError> {
        let pending = git::diff_observations(Some(previous), current);
        self.record_branch_events(project_id, &pending, source)
    }

    // ------------------------------------------------------------------ restore / gc

    pub fn restore(
        &mut self,
        root: &Path,
        target_snapshot_id: i64,
        scope: &RestoreScope,
        force_overwrite_conflicts: bool,
    ) -> Result<RestoreOutcome, CoreError> {
        self.restore_filtered(
            root,
            target_snapshot_id,
            scope,
            force_overwrite_conflicts,
            None,
        )
    }

    /// Like [`Engine::restore`], with an optional path filter applied to
    /// `UndoRun` (selective undo of some files touched by a run).
    pub fn restore_filtered(
        &mut self,
        root: &Path,
        target_snapshot_id: i64,
        scope: &RestoreScope,
        force_overwrite_conflicts: bool,
        filter_rel_paths: Option<&[PathBuf]>,
    ) -> Result<RestoreOutcome, CoreError> {
        self.restore_with_options(
            root,
            target_snapshot_id,
            scope,
            force_overwrite_conflicts,
            filter_rel_paths,
            false,
            false,
        )
    }

    /// Full restore entry point with explicit Git branch handling.
    #[allow(clippy::too_many_arguments)]
    pub fn restore_with_options(
        &mut self,
        root: &Path,
        target_snapshot_id: i64,
        scope: &RestoreScope,
        force_overwrite_conflicts: bool,
        filter_rel_paths: Option<&[PathBuf]>,
        switch_branch: bool,
        ignore_branch_mismatch: bool,
    ) -> Result<RestoreOutcome, CoreError> {
        restore::perform_restore(
            self,
            root,
            target_snapshot_id,
            scope,
            force_overwrite_conflicts,
            filter_rel_paths,
            switch_branch,
            ignore_branch_mismatch,
        )
    }

    pub fn gc(&mut self) -> Result<GcStats, CoreError> {
        gc::run_gc(self)
    }
}

fn is_binary_bytes(bytes: &[u8]) -> bool {
    let probe = &bytes[..bytes.len().min(8192)];
    probe.contains(&0)
}

fn text_unified_diff(rel_path: &str, old_bytes: &[u8], new_bytes: &[u8]) -> String {
    let old_text = String::from_utf8_lossy(old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);
    let diff = TextDiff::from_lines(old_text.as_ref(), new_text.as_ref());
    let rendered = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{rel_path}"), &format!("b/{rel_path}"))
        .to_string();
    truncate_diff(rendered)
}

fn truncate_diff(mut text: String) -> String {
    if text.len() <= MAX_DIFF_BYTES {
        return text;
    }
    let mut cut = MAX_DIFF_BYTES;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text.push_str("\n... (diff dipotong karena terlalu besar)\n");
    text
}

/// Validate that a snapshot id exists for the project (helper for daemon).
pub fn snapshot_info(engine: &Engine, project_id: &str, snapshot_id: i64) -> Result<Snapshot, CoreError> {
    engine
        .db
        .get_snapshot(project_id, snapshot_id)?
        .ok_or(CoreError::SnapshotNotFound(snapshot_id))
}

/// Convenience for clients that only have a `RestoreResult`.
pub fn restored_summary(result: &RestoreResult) -> &str {
    &result.summary
}
