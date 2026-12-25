//! Snapshot retention/pruning and orphan blob garbage collection.

use crate::db::now_ms;
use crate::engine::Engine;
use crate::CoreError;
use snapback_protocol::GcStats;
use std::collections::HashSet;
use std::fs;
use std::time::{Duration, SystemTime};

pub(crate) fn run_gc(engine: &mut Engine) -> Result<GcStats, CoreError> {
    let mut stats = GcStats::default();
    let now = now_ms();
    let retention_ms = if engine.config.retention_days > 0 {
        engine.config.retention_days.saturating_mul(86_400_000)
    } else {
        0
    };

    let projects = engine.db.list_projects()?;
    for project in &projects {
        // Newest first.
        let snapshots = engine.db.list_snapshots(&project.id, 0)?;
        if snapshots.is_empty() {
            continue;
        }

        let mut protected: HashSet<i64> = HashSet::new();
        for (index, snapshot) in snapshots.iter().enumerate() {
            let has_manual_label = snapshot
                .label
                .as_deref()
                .map(|l| !l.trim().is_empty())
                .unwrap_or(false)
                && !snapshot.is_safety_backup;
            if index == 0 || has_manual_label || snapshot.pinned {
                protected.insert(snapshot.id);
            }
        }

        let mut to_delete: HashSet<i64> = HashSet::new();

        // 1) Age-based pruning.
        if retention_ms > 0 {
            for snapshot in &snapshots {
                if now.saturating_sub(snapshot.created_at) > retention_ms
                    && !protected.contains(&snapshot.id)
                {
                    to_delete.insert(snapshot.id);
                }
            }
        }

        // 2) Size-budget pruning (oldest non-protected snapshots first).
        let budget = engine.config.max_project_bytes;
        if budget > 0 {
            let mut seen_hashes: HashSet<String> = HashSet::new();
            let mut total: u64 = 0;
            for snapshot in &snapshots {
                for file in &snapshot.files {
                    if seen_hashes.insert(file.blob_hash.clone()) {
                        total = total.saturating_add(file.size_bytes);
                    }
                }
                if total > budget && !protected.contains(&snapshot.id) {
                    to_delete.insert(snapshot.id);
                }
            }
        }

        for snapshot in &snapshots {
            if to_delete.contains(&snapshot.id) && engine.db.delete_snapshot(snapshot.id)? {
                stats.snapshots_deleted += 1;
            }
        }
    }

    // 3) Orphan blob sweep: any blob no longer referenced by snapshot_files.
    let (blobs_deleted, bytes_reclaimed) = cleanup_orphan_blobs(engine, None)?;
    stats.blobs_deleted += blobs_deleted;
    stats.bytes_reclaimed += bytes_reclaimed;

    // 4) Old trash pruning (best effort).
    if retention_ms > 0 {
        prune_trash(engine, now, retention_ms);
    }

    Ok(stats)
}

/// Delete blobs no longer referenced by any snapshot (including trashed
/// snapshots and soft-deleted projects). Optionally restricted to one project.
pub(crate) fn cleanup_orphan_blobs(
    engine: &Engine,
    only_project: Option<&str>,
) -> Result<(u64, u64), CoreError> {
    let mut blobs_deleted = 0u64;
    let mut bytes_reclaimed = 0u64;
    let referenced = engine.db.referenced_hashes_by_project()?;
    let empty: HashSet<String> = HashSet::new();
    let projects_dir = engine.data_dir.join("projects");
    let Ok(entries) = fs::read_dir(&projects_dir) else {
        return Ok((0, 0));
    };
    for entry in entries.flatten() {
        let project_dir = entry.path();
        if !project_dir.is_dir() {
            continue;
        }
        let project_id = entry.file_name().to_string_lossy().to_string();
        if let Some(only) = only_project {
            if project_id != only {
                continue;
            }
        }
        let blobs_root = project_dir.join("blobs");
        if !blobs_root.is_dir() {
            continue;
        }
        let refs = referenced.get(&project_id).unwrap_or(&empty);
        let store = crate::storage::BlobStore::new(blobs_root, engine.config.zstd_level)?;
        for (hash, _path, _size) in store.list_blobs()? {
            if !refs.contains(&hash) {
                let removed = store.remove(&hash)?;
                if removed > 0 {
                    blobs_deleted += 1;
                    bytes_reclaimed += removed;
                }
            }
        }
    }
    Ok((blobs_deleted, bytes_reclaimed))
}

fn prune_trash(engine: &Engine, now_ms: i64, retention_ms: i64) {
    let trash = engine.data_dir.join("trash");
    let Ok(projects) = fs::read_dir(&trash) else {
        return;
    };
    for project in projects.flatten() {
        let Ok(buckets) = fs::read_dir(project.path()) else {
            continue;
        };
        for bucket in buckets.flatten() {
            let Some(name) = bucket.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };
            let Ok(timestamp) = name.parse::<i64>() else {
                continue;
            };
            if now_ms.saturating_sub(timestamp) > retention_ms {
                let _ = fs::remove_dir_all(bucket.path());
            }
        }
    }
}

/// Remove trash folders older than `max_age` (used by tests / manual cleanup).
#[allow(dead_code)]
pub fn purge_trash_older_than(engine: &Engine, max_age: Duration) {
    let age_ms = max_age.as_millis().min(i64::MAX as u128) as i64;
    prune_trash(engine, now_ms(), age_ms);
    let _ = SystemTime::now();
}
