//! Restore engine: FullProject, OnlyFiles, UndoRun, conflict detection,
//! automatic safety backup and safe deletion through the internal trash.

use crate::db::now_ms;
use crate::engine::{
    diff_manifests, normalize_client_rel_path, safe_join, Engine,
};
use crate::git;
use crate::summary::{format_time_hms, restore_summary};
use crate::watcher::is_executable_metadata;
use crate::CoreError;
use snapback_protocol::{
    ConflictFile, FileChange, RestoreResult, RestoreScope, Snapshot, SnapshotFileEntry,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Details shown when a snapshot belongs to a different Git branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMismatchInfo {
    pub current_branch: Option<String>,
    pub snapshot_branch: String,
    pub can_switch: bool,
    pub message: String,
}

/// Result of planning + executing a restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    Restored(RestoreResult),
    Conflicts(Vec<ConflictFile>),
    BranchMismatch(BranchMismatchInfo),
}

#[derive(Debug, Clone)]
struct PlannedOp {
    rel_path: String,
    kind: OpKind,
}

#[derive(Debug, Clone)]
enum OpKind {
    Write(SnapshotFileEntry),
    Delete,
}

struct PlanResult {
    ops: Vec<PlannedOp>,
    conflicts: Vec<ConflictFile>,
    skipped: Vec<String>,
    reference_snapshot_id: i64,
    reference_created_at: i64,
    reference_summary: String,
    context_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DiskState {
    Missing,
    Symlink,
    NotRegularFile,
    File { hash: String, is_executable: bool },
}

impl DiskState {
    fn hash_repr(&self) -> Option<String> {
        match self {
            DiskState::Missing => None,
            DiskState::File { hash, .. } => Some(hash.clone()),
            DiskState::Symlink => Some("<symlink>".to_string()),
            DiskState::NotRegularFile => Some("<bukan-file-biasa>".to_string()),
        }
    }
}

/// Inspect a path without following symlinks and hash its content when regular.
fn disk_state(path: &Path) -> Result<DiskState, CoreError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(DiskState::Missing),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() {
        return Ok(DiskState::Symlink);
    }
    if !meta.is_file() {
        return Ok(DiskState::NotRegularFile);
    }
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(DiskState::Missing),
        Err(err) => return Err(err.into()),
    };
    Ok(DiskState::File {
        hash: blake3::hash(&data).to_hex().to_string(),
        is_executable: is_executable_metadata(&meta),
    })
}

fn manifest_map(files: &[SnapshotFileEntry]) -> BTreeMap<String, SnapshotFileEntry> {
    files
        .iter()
        .map(|entry| (entry.rel_path.clone(), entry.clone()))
        .collect()
}

/// Git's internal `.git` metadata is monitored when hidden watching is opted
/// in, but restore must never overwrite or delete it (that would corrupt the
/// repository or silently move HEAD).
pub fn is_git_internal_path(rel_path: &str) -> bool {
    rel_path
        .split(['/', '\\'])
        .any(|segment| segment == ".git")
}

fn state_matches_entry(state: &DiskState, entry: &SnapshotFileEntry) -> bool {
    match state {
        DiskState::File {
            hash,
            is_executable,
        } => {
            hash == &entry.blob_hash
                && (!cfg!(unix) || *is_executable == entry.is_executable)
        }
        _ => false,
    }
}

fn project_root(project_root: &str) -> PathBuf {
    PathBuf::from(project_root)
}

fn target_branch(
    engine: &Engine,
    project_id: &str,
    target_snapshot_id: i64,
    scope: &RestoreScope,
) -> Result<Option<String>, CoreError> {
    let snapshot = match scope {
        RestoreScope::UndoRun { run_id } => engine.db.snapshots_for_run(run_id)?.into_iter().next(),
        _ => engine.db.get_snapshot(project_id, target_snapshot_id)?,
    };
    Ok(snapshot.and_then(|snap| snap.git_branch))
}

pub(crate) fn perform_restore(
    engine: &mut Engine,
    root: &Path,
    target_snapshot_id: i64,
    scope: &RestoreScope,
    force_overwrite_conflicts: bool,
    filter_rel_paths: Option<&[PathBuf]>,
    switch_branch: bool,
    ignore_branch_mismatch: bool,
) -> Result<RestoreOutcome, CoreError> {
    let project = engine.resolve_project(root)?;
    let root_path = project_root(&project.root_path);

    // Branch awareness: restoring files never changes branches implicitly.
    let snapshot_branch = target_branch(engine, &project.id, target_snapshot_id, scope)?;
    let status = git::status(&root_path);
    let mut pre_switch_safety: Option<Snapshot> = None;
    if status.is_repo {
        if let Some(snapshot_branch) = &snapshot_branch {
            let differs = if status.detached {
                true
            } else {
                status.current_branch.as_deref() != Some(snapshot_branch.as_str())
            };
            if differs {
                let branch_exists = status
                    .branches
                    .iter()
                    .any(|branch| branch.name == *snapshot_branch);
                let can_switch = status.can_manage && branch_exists;
                if switch_branch {
                    if !status.can_manage {
                        return Err(CoreError::Invalid(
                            "tidak bisa berpindah branch karena folder proyek bukan root repositori Git"
                                .into(),
                        ));
                    }
                    if !branch_exists {
                        return Err(CoreError::Invalid(format!(
                            "branch '{snapshot_branch}' dari snapshot sudah tidak ada di repositori"
                        )));
                    }
                    // Preserve the pre-switch state (files + branch) before
                    // asking Git to change branches.
                    let safety = engine
                        .create_snapshot(
                            &project.id,
                            &root_path,
                            "safety",
                            None,
                            None,
                            true,
                            true,
                            None,
                        )?
                        .ok_or_else(|| CoreError::Invalid("gagal membuat safety backup".into()))?;
                    let after_status = git::switch_branch(&root_path, snapshot_branch)?;
                    let _ = engine.record_branch_observation_diff(
                        &project.id,
                        &status,
                        &after_status,
                        "restore",
                    )?;
                    pre_switch_safety = Some(safety);
                } else if !ignore_branch_mismatch {
                    let current_label = if status.detached {
                        "detached HEAD".to_string()
                    } else {
                        status
                            .current_branch
                            .clone()
                            .unwrap_or_else(|| "(tanpa branch)".to_string())
                    };
                    let mut message = format!(
                        "Snapshot ini dibuat di branch '{snapshot_branch}', sedangkan branch aktif sekarang '{current_label}'."
                    );
                    if can_switch {
                        message.push_str(
                            " Pulihkan file saja, atau pindah ke branch snapshot lalu pulihkan.",
                        );
                    } else if !status.can_manage {
                        message.push_str(" Folder proyek ini bukan root repositori Git, jadi Snapback tidak dapat memindahkan branch.");
                    } else {
                        message.push_str(&format!(
                            " Branch '{snapshot_branch}' sudah tidak ada, jadi hanya restore file yang tersedia."
                        ));
                    }
                    return Ok(RestoreOutcome::BranchMismatch(BranchMismatchInfo {
                        current_branch: status.current_branch,
                        snapshot_branch: snapshot_branch.clone(),
                        can_switch,
                        message,
                    }));
                }
            }
        }
    }

    let plan = match scope {
        RestoreScope::FullProject => {
            plan_full(engine, &project.id, &root_path, target_snapshot_id)?
        }
        RestoreScope::OnlyFiles { rel_paths } => {
            plan_only_files(engine, &project.id, &root_path, target_snapshot_id, rel_paths)?
        }
        RestoreScope::UndoRun { run_id } => {
            plan_undo_run(engine, &project.id, &root_path, run_id, filter_rel_paths)?
        }
    };

    if !plan.conflicts.is_empty() && !force_overwrite_conflicts {
        return Ok(RestoreOutcome::Conflicts(plan.conflicts));
    }

    let mut skipped = plan.skipped.clone();
    let time_text = format_time_hms(plan.reference_created_at);

    if plan.ops.is_empty() {
        let summary = restore_summary(&time_text, 0, 0, skipped.len());
        let mut message = build_ai_message(&plan, &summary, &[], &[], &skipped);
        let mut post_id = None;
        if let Some(safety) = &pre_switch_safety {
            if let Some(branch) = &snapshot_branch {
                message.push_str(&format!(
                    "\nBranch Git sudah dipindahkan ke '{branch}' sebelum pemulihan."
                ));
            }
            if let Ok(Some(post)) = engine.create_snapshot(
                &project.id,
                &root_path,
                "restore",
                None,
                None,
                false,
                true,
                Some(&summary),
            ) {
                post_id = Some(post.id);
            }
            return Ok(RestoreOutcome::Restored(RestoreResult {
                snapshot_id: plan.reference_snapshot_id,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                skipped_files: skipped,
                safety_backup_id: Some(safety.id),
                post_restore_snapshot_id: post_id,
                summary,
                message_for_ai: message,
            }));
        }
        return Ok(RestoreOutcome::Restored(RestoreResult {
            snapshot_id: plan.reference_snapshot_id,
            restored_files: Vec::new(),
            deleted_files: Vec::new(),
            skipped_files: skipped,
            safety_backup_id: None,
            post_restore_snapshot_id: None,
            summary,
            message_for_ai: message,
        }));
    }

    // Mandatory safety backup: snapshot the current disk state before touching
    // anything. If this fails, the restore is aborted.
    let switched_branch = pre_switch_safety.is_some();
    let safety = match pre_switch_safety {
        Some(safety) => safety,
        None => engine
            .create_snapshot(
                &project.id,
                &root_path,
                "safety",
                None,
                None,
                true,
                true,
                None,
            )?
            .ok_or_else(|| CoreError::Invalid("gagal membuat safety backup".into()))?,
    };

    let blobs = engine.blob_store(&project.id)?;
    let trash_ts = now_ms();
    let mut restored_files: Vec<String> = Vec::new();
    let mut deleted_files: Vec<String> = Vec::new();

    for op in &plan.ops {
        match &op.kind {
            OpKind::Write(entry) => {
                let dest = safe_join(&root_path, &op.rel_path)?;
                let bytes = blobs.get(&entry.blob_hash)?;
                write_restored_file(engine, &dest, &bytes, entry.is_executable)?;
                restored_files.push(op.rel_path.clone());
            }
            OpKind::Delete => {
                let dest = safe_join(&root_path, &op.rel_path)?;
                match move_to_trash(engine, &project.id, &op.rel_path, &dest, trash_ts)? {
                    true => deleted_files.push(op.rel_path.clone()),
                    false => skipped.push(op.rel_path.clone()),
                }
            }
        }
    }

    let summary = restore_summary(
        &time_text,
        restored_files.len(),
        deleted_files.len(),
        skipped.len(),
    );

    let post = engine.create_snapshot(
        &project.id,
        &root_path,
        "restore",
        None,
        None,
        false,
        true,
        Some(&summary),
    )?;
    let mut message = build_ai_message(&plan, &summary, &restored_files, &deleted_files, &skipped);
    if let Some(branch) = &snapshot_branch {
        if switched_branch {
            message.push_str(&format!(
                "\nBranch Git sudah dipindahkan ke '{branch}' sebelum pemulihan."
            ));
        }
    }

    Ok(RestoreOutcome::Restored(RestoreResult {
        snapshot_id: plan.reference_snapshot_id,
        restored_files,
        deleted_files,
        skipped_files: skipped,
        safety_backup_id: Some(safety.id),
        post_restore_snapshot_id: post.map(|s| s.id),
        summary,
        message_for_ai: message,
    }))
}

fn plan_full(
    engine: &Engine,
    project_id: &str,
    root: &Path,
    target_snapshot_id: i64,
) -> Result<PlanResult, CoreError> {
    let target = engine
        .db
        .get_snapshot(project_id, target_snapshot_id)?
        .ok_or(CoreError::SnapshotNotFound(target_snapshot_id))?;
    let latest = engine.db.latest_snapshot(project_id)?;
    let target_map = manifest_map(&target.files);
    let latest_files = latest.map(|s| s.files).unwrap_or_default();

    let mut ops = Vec::new();
    let mut skipped = Vec::new();

    for (rel, entry) in &target_map {
        let state = disk_state(&root.join(rel))?;
        if state_matches_entry(&state, entry) {
            continue;
        }
        if is_git_internal_path(rel) {
            skipped.push(rel.clone());
            continue;
        }
        // A path occupied by a directory cannot be replaced by a file safely.
        if matches!(state, DiskState::NotRegularFile) {
            skipped.push(rel.clone());
            continue;
        }
        ops.push(PlannedOp {
            rel_path: rel.clone(),
            kind: OpKind::Write(entry.clone()),
        });
    }

    // Delete only files that Snapback tracked and that did not exist at the
    // target snapshot. Untracked files (.env, secrets, ignored files) are
    // never part of `latest_files`, so they are never touched.
    for entry in &latest_files {
        if target_map.contains_key(&entry.rel_path) {
            continue;
        }
        let state = disk_state(&root.join(&entry.rel_path))?;
        match state {
            DiskState::Missing => {}
            DiskState::File { .. } => {
                if is_git_internal_path(&entry.rel_path) {
                    skipped.push(entry.rel_path.clone());
                } else {
                    ops.push(PlannedOp {
                        rel_path: entry.rel_path.clone(),
                        kind: OpKind::Delete,
                    })
                }
            }
            DiskState::Symlink | DiskState::NotRegularFile => skipped.push(entry.rel_path.clone()),
        }
    }

    Ok(PlanResult {
        ops,
        conflicts: Vec::new(),
        skipped,
        reference_snapshot_id: target.id,
        reference_created_at: target.created_at,
        reference_summary: target.summary.clone(),
        context_label: format!("kondisi pukul {}", format_time_hms(target.created_at)),
    })
}

fn plan_only_files(
    engine: &Engine,
    project_id: &str,
    root: &Path,
    target_snapshot_id: i64,
    rel_paths: &[PathBuf],
) -> Result<PlanResult, CoreError> {
    let target = engine
        .db
        .get_snapshot(project_id, target_snapshot_id)?
        .ok_or(CoreError::SnapshotNotFound(target_snapshot_id))?;
    let latest = engine.db.latest_snapshot(project_id)?;
    let target_map = manifest_map(&target.files);
    let latest_map: BTreeMap<String, SnapshotFileEntry> = latest
        .map(|s| manifest_map(&s.files))
        .unwrap_or_default();

    let mut normalized: BTreeSet<String> = BTreeSet::new();
    for rel in rel_paths {
        let rel_str = rel.to_string_lossy();
        normalized.insert(normalize_client_rel_path(&rel_str)?);
    }
    if normalized.is_empty() {
        return Err(CoreError::Invalid(
            "tidak ada file yang dipilih untuk dipulihkan".into(),
        ));
    }

    let mut ops = Vec::new();
    let mut skipped = Vec::new();

    for rel in normalized {
        if is_git_internal_path(&rel) {
            skipped.push(rel);
            continue;
        }
        let state = disk_state(&root.join(&rel))?;
        match target_map.get(&rel) {
            Some(entry) => {
                if state_matches_entry(&state, entry) {
                    continue;
                }
                if matches!(state, DiskState::NotRegularFile) {
                    skipped.push(rel);
                    continue;
                }
                ops.push(PlannedOp {
                    rel_path: rel,
                    kind: OpKind::Write(entry.clone()),
                });
            }
            None => {
                if latest_map.contains_key(&rel) {
                    match state {
                        DiskState::File { .. } => ops.push(PlannedOp {
                            rel_path: rel,
                            kind: OpKind::Delete,
                        }),
                        DiskState::Missing => {}
                        DiskState::Symlink | DiskState::NotRegularFile => skipped.push(rel),
                    }
                } else {
                    // Never delete a file Snapback never tracked.
                    skipped.push(rel);
                }
            }
        }
    }

    Ok(PlanResult {
        ops,
        conflicts: Vec::new(),
        skipped,
        reference_snapshot_id: target.id,
        reference_created_at: target.created_at,
        reference_summary: target.summary.clone(),
        context_label: format!("kondisi pukul {}", format_time_hms(target.created_at)),
    })
}

fn plan_undo_run(
    engine: &Engine,
    project_id: &str,
    root: &Path,
    run_id: &str,
    filter_rel_paths: Option<&[PathBuf]>,
) -> Result<PlanResult, CoreError> {
    let run = engine
        .db
        .get_run(run_id)?
        .ok_or_else(|| CoreError::RunNotFound(run_id.to_string()))?;
    if run.project_id != project_id {
        return Err(CoreError::Invalid(format!(
            "run {run_id} bukan milik proyek ini"
        )));
    }

    let snapshots = engine.db.snapshots_for_run(run_id)?;
    let baseline = snapshots
        .first()
        .cloned()
        .ok_or_else(|| CoreError::Invalid(format!("run {run_id} tidak memiliki snapshot awal")))?;
    let mut after = snapshots
        .last()
        .cloned()
        .unwrap_or_else(|| baseline.clone());
    if after.id == baseline.id {
        if let Some(latest) = engine.db.latest_snapshot(project_id)? {
            if latest.id != baseline.id {
                after = latest;
            }
        }
    }

    let baseline_map = manifest_map(&baseline.files);
    let after_map = manifest_map(&after.files);
    let mut candidates: BTreeMap<String, FileChange> =
        diff_manifests(&baseline.files, &after.files)
            .into_iter()
            .map(|change| (change.rel_path.clone(), change))
            .collect();

    // Parallel-run attribution: when runs overlap in time and another run that
    // ended earlier already owns a file with the same resulting hash, yield
    // that file to the earlier run. Edits made after another run ended change
    // the hash, so the file stays with this run (and later conflicts).
    if !candidates.is_empty() {
        let run_end = run.ended_at.unwrap_or_else(now_ms);
        let all_runs = engine.db.list_runs(project_id, 0)?;
        for other in all_runs {
            if other.id == run_id {
                continue;
            }
            let Some(other_end) = other.ended_at else {
                continue;
            };
            if other_end > run_end {
                continue;
            }
            if other.started_at > run_end || other_end < run.started_at {
                continue;
            }
            let other_snaps = engine.db.snapshots_for_run(&other.id)?;
            if other_snaps.len() < 2 {
                continue;
            }
            let (Some(first), Some(last)) = (other_snaps.first(), other_snaps.last()) else {
                continue;
            };
            let other_after = manifest_map(&last.files);
            for change in diff_manifests(&first.files, &last.files) {
                if !candidates.contains_key(&change.rel_path) {
                    continue;
                }
                let same_content = match (
                    other_after.get(&change.rel_path),
                    after_map.get(&change.rel_path),
                ) {
                    (Some(a), Some(b)) => {
                        a.blob_hash == b.blob_hash && a.is_executable == b.is_executable
                    }
                    _ => false,
                };
                if same_content {
                    candidates.remove(&change.rel_path);
                }
            }
        }
    }

    // Optional selective undo: keep only the explicitly requested files.
    if let Some(filter) = filter_rel_paths {
        let mut allowed: BTreeSet<String> = BTreeSet::new();
        for rel in filter {
            allowed.insert(normalize_client_rel_path(&rel.to_string_lossy())?);
        }
        candidates.retain(|rel, _| allowed.contains(rel));
    }

    // `.git` internals are monitored but never part of an undo operation.
    candidates.retain(|rel, _| !is_git_internal_path(rel));

    let mut ops = Vec::new();
    let mut conflicts = Vec::new();
    let mut skipped = Vec::new();

    for rel in candidates.keys() {
        let state = disk_state(&root.join(rel))?;
        let desired = baseline_map.get(rel);
        let expected_after = after_map.get(rel);

        let current_repr = state.hash_repr();
        let expected_repr = expected_after.map(|entry| entry.blob_hash.clone());
        if current_repr != expected_repr {
            conflicts.push(ConflictFile {
                rel_path: rel.clone(),
                current_hash: current_repr,
                expected_hash: expected_repr,
                reason: format!(
                    "file sudah berubah lagi setelah sesi {} selesai",
                    run.actor
                ),
            });
        }

        match desired {
            Some(entry) => {
                if !state_matches_entry(&state, entry) {
                    if matches!(state, DiskState::NotRegularFile) {
                        skipped.push(rel.clone());
                    } else {
                        ops.push(PlannedOp {
                            rel_path: rel.clone(),
                            kind: OpKind::Write(entry.clone()),
                        });
                    }
                }
            }
            None => match state {
                DiskState::File { .. } => ops.push(PlannedOp {
                    rel_path: rel.clone(),
                    kind: OpKind::Delete,
                }),
                DiskState::Missing => {}
                DiskState::Symlink | DiskState::NotRegularFile => skipped.push(rel.clone()),
            },
        }
    }

    Ok(PlanResult {
        ops,
        conflicts,
        skipped,
        reference_snapshot_id: baseline.id,
        reference_created_at: baseline.created_at,
        reference_summary: baseline.summary.clone(),
        context_label: format!("kondisi sebelum sesi {}", run.actor),
    })
}

fn build_ai_message(
    plan: &PlanResult,
    summary: &str,
    restored: &[String],
    deleted: &[String],
    skipped: &[String],
) -> String {
    let mut message = String::new();
    message.push_str(&format!(
        "[Snapback] Saya baru saja mengembalikan proyek ke {}.\n",
        plan.context_label
    ));
    message.push_str(&format!("Ringkasan: {summary}\n"));
    if !plan.reference_summary.trim().is_empty() {
        message.push_str(&format!("Perubahan yang dibatalkan: {}\n", plan.reference_summary));
    }
    if !restored.is_empty() {
        message.push_str(&format!("File dipulihkan: {}\n", restored.join(", ")));
    }
    if !deleted.is_empty() {
        message.push_str(&format!("File dihapus: {}\n", deleted.join(", ")));
    }
    if !skipped.is_empty() {
        message.push_str(&format!("File dilewati: {}\n", skipped.join(", ")));
    }
    message.push_str(
        "Kondisi file di disk sekarang sudah sesuai dengan titik tersebut. Mohon baca ulang file yang relevan sebelum melanjutkan dan jangan memakai isi file dari ingatan sebelum pemulihan ini.",
    );
    message
}

fn is_lock_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
    ) || matches!(err.raw_os_error(), Some(5) | Some(32) | Some(33))
}

fn rename_with_retry(from: &Path, to: &Path, engine: &Engine) -> Result<(), CoreError> {
    let retries = engine.config.restore_retries.max(1);
    let delay = Duration::from_millis(engine.config.restore_retry_delay_ms);
    let mut last_err: Option<io::Error> = None;

    for attempt in 0..retries {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if is_lock_error(&err) => {
                last_err = Some(err);
                if attempt + 1 < retries {
                    std::thread::sleep(delay);
                }
            }
            Err(err) => return Err(err.into()),
        }
    }

    let detail = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "unknown error".to_string());
    Err(CoreError::FileLocked(format!(
        "gagal menulis {} karena file sedang dikunci atau dilindungi (mungkin editor/dev server masih membukanya): {detail}",
        to.display()
    )))
}

fn remove_symlink_with_retry(path: &Path, engine: &Engine) -> Result<(), CoreError> {
    let retries = engine.config.restore_retries.max(1);
    let delay = Duration::from_millis(engine.config.restore_retry_delay_ms);
    let is_dir_link = fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false);
    let mut last_err: Option<io::Error> = None;
    for attempt in 0..retries {
        let result = if is_dir_link {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        };
        match result {
            Ok(()) => return Ok(()),
            Err(err) if is_lock_error(&err) => {
                last_err = Some(err);
                if attempt + 1 < retries {
                    std::thread::sleep(delay);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        }
    }
    Err(CoreError::FileLocked(format!(
        "gagal mengganti symlink {}: {}",
        path.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    )))
}

fn write_restored_file(
    engine: &Engine,
    dest: &Path,
    bytes: &[u8],
    executable: bool,
) -> Result<(), CoreError> {
    let parent = dest
        .parent()
        .ok_or_else(|| CoreError::Invalid(format!("path tanpa folder induk: {}", dest.display())))?;
    fs::create_dir_all(parent)?;

    if let Ok(meta) = fs::symlink_metadata(dest) {
        if meta.file_type().is_symlink() {
            remove_symlink_with_retry(dest, engine)?;
        } else if meta.is_dir() {
            return Err(CoreError::Invalid(format!(
                "tidak bisa memulihkan file karena path adalah folder: {}",
                dest.display()
            )));
        }
    }

    let tmp = parent.join(format!(
        ".snapback-restore-{}.tmp",
        &uuid::Uuid::new_v4().to_string()[..12]
    ));
    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        if let Err(err) = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(&tmp);
            return Err(err.into());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = executable;
    }

    match rename_with_retry(&tmp, dest, engine) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(err)
        }
    }
}

fn move_to_trash(
    engine: &Engine,
    project_id: &str,
    rel_path: &str,
    dest: &Path,
    timestamp: i64,
) -> Result<bool, CoreError> {
    let meta = match fs::symlink_metadata(dest) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(false);
    }

    let trash_root = engine
        .data_dir
        .join("trash")
        .join(project_id)
        .join(timestamp.to_string());
    let trash_dest = safe_join(&trash_root, rel_path)?;
    if let Some(parent) = trash_dest.parent() {
        fs::create_dir_all(parent)?;
    }

    match rename_with_retry(dest, &trash_dest, engine) {
        Ok(()) => Ok(true),
        Err(CoreError::FileLocked(message)) => Err(CoreError::FileLocked(message)),
        Err(_cross_device) => {
            // Different volume (or rename unsupported): copy then remove.
            let bytes = fs::read(dest)?;
            fs::write(&trash_dest, &bytes)?;
            remove_with_retry(dest, engine)?;
            Ok(true)
        }
    }
}

fn remove_with_retry(path: &Path, engine: &Engine) -> Result<(), CoreError> {
    let retries = engine.config.restore_retries.max(1);
    let delay = Duration::from_millis(engine.config.restore_retry_delay_ms);
    let mut last_err: Option<io::Error> = None;
    for attempt in 0..retries {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) if is_lock_error(&err) => {
                last_err = Some(err);
                if attempt + 1 < retries {
                    std::thread::sleep(delay);
                }
            }
            Err(err) => return Err(err.into()),
        }
    }
    Err(CoreError::FileLocked(format!(
        "gagal menghapus {} karena file sedang dikunci: {}",
        path.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    )))
}

/// Useful for tests and the daemon: inspect a snapshot's manifest map.
#[allow(dead_code)]
pub(crate) fn snapshot_map(snapshot: &Snapshot) -> BTreeMap<String, SnapshotFileEntry> {
    manifest_map(&snapshot.files)
}
