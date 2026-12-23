use snapback_core::watcher::spawn_watcher;
use snapback_core::{safe_join, CoreError, Engine, EngineConfig, RestoreOutcome};
use snapback_protocol::{FileChangeKind, RestoreResult, RestoreScope, Snapshot};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use tempfile::TempDir;

fn setup() -> (TempDir, PathBuf, PathBuf, Engine) {
    setup_with(|_| {})
}

fn setup_with(tweak: impl FnOnce(&mut EngineConfig)) -> (TempDir, PathBuf, PathBuf, Engine) {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let mut config = EngineConfig::default();
    config.auto_gc = false;
    tweak(&mut config);
    let engine = Engine::open_with_config(&data, config).unwrap();
    (tmp, data, project, engine)
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

fn expect_restored(outcome: RestoreOutcome) -> RestoreResult {
    match outcome {
        RestoreOutcome::Restored(result) => result,
        RestoreOutcome::Conflicts(conflicts) => panic!("tidak diharapkan ada konflik: {conflicts:?}"),
    }
}

fn expect_conflicts(outcome: RestoreOutcome) -> Vec<snapback_protocol::ConflictFile> {
    match outcome {
        RestoreOutcome::Conflicts(conflicts) => conflicts,
        RestoreOutcome::Restored(result) => panic!("diharapkan konflik, tapi restore sukses: {result:?}"),
    }
}

fn file_exists_recursive(dir: &Path, name: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if file_exists_recursive(&path, name) {
                return true;
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return true;
        }
    }
    false
}

fn blob_file_path(data: &Path, project_id: &str, content: &str) -> PathBuf {
    let hash = blake3::hash(content.as_bytes()).to_hex().to_string();
    data.join("projects")
        .join(project_id)
        .join("blobs")
        .join(&hash[..2])
        .join(&hash)
}

#[test]
fn full_project_restore_reverts_everything_with_safety_backup() {
    let (_tmp, data, project, mut engine) = setup();
    write(&project, "a.txt", "alpha v1");
    write(&project, "nested/b.txt", "beta v1");
    let s1 = engine
        .create_checkpoint(&project, "manual", Some("awal"), None)
        .unwrap();

    write(&project, "a.txt", "alpha v2");
    write(&project, "c.txt", "gamma");
    fs::remove_file(project.join("nested/b.txt")).unwrap();
    let s2 = engine.create_checkpoint(&project, "cli:codex", None, None).unwrap();
    assert_eq!(s2.changed_count, 3);
    let kinds: Vec<(String, FileChangeKind)> = s2
        .changes
        .iter()
        .map(|c| (c.rel_path.clone(), c.kind))
        .collect();
    assert!(kinds.contains(&("a.txt".into(), FileChangeKind::Modified)));
    assert!(kinds.contains(&("c.txt".into(), FileChangeKind::Added)));
    assert!(kinds.contains(&("nested/b.txt".into(), FileChangeKind::Deleted)));
    assert!(s2.summary.starts_with("Mengubah 2 file") || s2.summary.contains("file"));

    let outcome = engine
        .restore(&project, s1.id, &RestoreScope::FullProject, false)
        .unwrap();
    let result = expect_restored(outcome);
    assert_eq!(read(&project, "a.txt"), "alpha v1");
    assert_eq!(read(&project, "nested/b.txt"), "beta v1");
    assert!(!project.join("c.txt").exists());
    assert_eq!(result.restored_files.len(), 2);
    assert_eq!(result.deleted_files, vec!["c.txt".to_string()]);
    assert!(result.safety_backup_id.is_some());
    assert!(result.post_restore_snapshot_id.is_some());
    assert!(result.message_for_ai.contains("[Snapback]"));
    assert!(result.message_for_ai.contains("a.txt"));

    // Removed tracked file went to internal trash, not hard-deleted.
    let project_id = engine.db().get_project(&snapback_core::root_key(&project)).unwrap().unwrap().id;
    assert!(file_exists_recursive(
        &data.join("trash").join(&project_id),
        "c.txt"
    ));

    let snaps: Vec<Snapshot> = engine.list_snapshots(&project, 20).unwrap();
    assert_eq!(snaps.len(), 4); // s2, safety, post-restore, s1
    assert!(snaps.iter().any(|s| s.is_safety_backup && s.source == "safety"));
    assert!(snaps.iter().any(|s| s.source == "restore" && s.id == result.post_restore_snapshot_id.unwrap()));
    assert!(snaps.iter().any(|s| {
        s.source == "restore" && s.summary.to_lowercase().contains("mengembalikan")
    }));
    assert!(snaps.iter().any(|s| s.id == s1.id));
}

#[test]
fn only_files_restore_leaves_other_changes_intact() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "a.txt", "a1");
    write(&project, "b.txt", "b1");
    let s1 = engine.create_checkpoint(&project, "manual", Some("awal"), None).unwrap();
    write(&project, "a.txt", "a2");
    write(&project, "b.txt", "b2");
    write(&project, "c.txt", "c-new");
    engine.create_checkpoint(&project, "manual", None, None).unwrap();

    let scope = RestoreScope::OnlyFiles {
        rel_paths: vec![PathBuf::from("a.txt")],
    };
    let result = expect_restored(engine.restore(&project, s1.id, &scope, false).unwrap());
    assert_eq!(read(&project, "a.txt"), "a1");
    assert_eq!(read(&project, "b.txt"), "b2");
    assert_eq!(read(&project, "c.txt"), "c-new");
    assert_eq!(result.restored_files, vec!["a.txt".to_string()]);
    assert!(result.deleted_files.is_empty());
}

#[test]
fn env_and_untracked_files_are_never_deleted() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, ".gitignore", "ignored.log\nlocal/\n");
    write(&project, ".env", "SECRET=1");
    write(&project, "node_modules/pkg/index.js", "module.exports = 1;");
    write(&project, "local/key.txt", "private-key");
    write(&project, "ignored.log", "log-1");
    write(&project, "tracked.txt", "v1");
    let s1 = engine.create_checkpoint(&project, "manual", Some("awal"), None).unwrap();
    let manifest: Vec<String> = s1.files.iter().map(|f| f.rel_path.clone()).collect();
    assert_eq!(manifest, vec!["tracked.txt".to_string()]);

    write(&project, "tracked.txt", "v2");
    write(&project, "new.txt", "new file");
    write(&project, ".env", "SECRET=2");
    write(&project, "node_modules/pkg/extra.js", "extra");
    write(&project, "ignored.log", "log-2");
    let s2 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    let manifest2: Vec<String> = s2.files.iter().map(|f| f.rel_path.clone()).collect();
    assert_eq!(
        manifest2,
        vec!["new.txt".to_string(), "tracked.txt".to_string()]
    );
    let result = expect_restored(
        engine
            .restore(&project, s1.id, &RestoreScope::FullProject, false)
            .unwrap(),
    );
    assert_eq!(read(&project, "tracked.txt"), "v1");
    assert!(!project.join("new.txt").exists());
    // Sensitive / ignored / never-tracked files survive untouched.
    assert_eq!(read(&project, ".env"), "SECRET=2");
    assert_eq!(read(&project, "node_modules/pkg/extra.js"), "extra");
    assert_eq!(read(&project, "ignored.log"), "log-2");
    assert_eq!(read(&project, "local/key.txt"), "private-key");
    assert_eq!(result.deleted_files, vec!["new.txt".to_string()]);

    // Created after the latest snapshot, so Snapback has never seen this path.
    write(&project, "untracked-after.txt", "never snapshotted");

    // Deleting via OnlyFiles an untracked path is refused (skipped).
    let scope = RestoreScope::OnlyFiles {
        rel_paths: vec![PathBuf::from(".env"), PathBuf::from("untracked-after.txt")],
    };
    let result2 = expect_restored(engine.restore(&project, s1.id, &scope, false).unwrap());
    assert_eq!(read(&project, ".env"), "SECRET=2");
    assert_eq!(read(&project, "untracked-after.txt"), "never snapshotted");
    assert_eq!(result2.skipped_files.len(), 2);
}

#[test]
fn parallel_subagents_different_files_selective_undo() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "a.txt", "a0");
    write(&project, "b.txt", "b0");

    let run_a = engine
        .begin_run(&project, None, "opencode/backend-api", Some("rapikan endpoint".into()))
        .unwrap();
    let run_b = engine
        .begin_run(
            &project,
            Some(run_a.id.clone()),
            "opencode/ui-fixer",
            Some("perbaiki tombol".into()),
        )
        .unwrap();

    // Subagent A edits its file, then finishes before B edits its own file.
    write(&project, "a.txt", "a1");
    engine.end_run(&run_a.id).unwrap();
    write(&project, "b.txt", "b1");
    engine.end_run(&run_b.id).unwrap();

    let runs = engine.list_runs(&project, 10).unwrap();
    let info_a = runs.iter().find(|r| r.id == run_a.id).unwrap();
    let info_b = runs.iter().find(|r| r.id == run_b.id).unwrap();
    assert_eq!(info_a.touched_files.len(), 1);
    assert_eq!(info_a.touched_files[0].rel_path, "a.txt");
    assert_eq!(info_b.parent_run_id.as_deref(), Some(run_a.id.as_str()));
    // B's baseline was taken before A's edit, so B's raw diff covers both files;
    // attribution to A only happens when undo/run attribution is computed.
    assert_eq!(info_b.touched_files.len(), 2);

    // Undo only subagent A.
    let scope = RestoreScope::UndoRun {
        run_id: run_a.id.clone(),
    };
    let result = expect_restored(engine.restore(&project, 0, &scope, false).unwrap());
    assert_eq!(read(&project, "a.txt"), "a0");
    assert_eq!(read(&project, "b.txt"), "b1", "hasil subagent B harus bertahan");
    assert_eq!(result.restored_files, vec!["a.txt".to_string()]);
    assert!(result.deleted_files.is_empty());
    assert!(result.message_for_ai.contains("opencode/backend-api"));

    // Undo subagent B only reverts B's file, leaving A's already-undone state.
    let scope_b = RestoreScope::UndoRun { run_id: run_b.id.clone() };
    let result_b = expect_restored(engine.restore(&project, 0, &scope_b, false).unwrap());
    assert_eq!(read(&project, "a.txt"), "a0");
    assert_eq!(read(&project, "b.txt"), "b0");
    assert_eq!(result_b.restored_files, vec!["b.txt".to_string()]);
}

#[test]
fn parallel_subagent_undo_of_added_file_removes_it() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "existing.txt", "base");
    let run_a = engine.begin_run(&project, None, "opencode/ui", None).unwrap();
    write(&project, "brand_new.txt", "hello");
    engine.end_run(&run_a.id).unwrap();
    let run_b = engine.begin_run(&project, Some(run_a.id.clone()), "opencode/api", None).unwrap();
    write(&project, "other_new.txt", "world");
    engine.end_run(&run_b.id).unwrap();

    let scope = RestoreScope::UndoRun { run_id: run_a.id.clone() };
    let result = expect_restored(engine.restore(&project, 0, &scope, false).unwrap());
    assert!(!project.join("brand_new.txt").exists());
    assert_eq!(read(&project, "other_new.txt"), "world");
    assert_eq!(result.deleted_files, vec!["brand_new.txt".to_string()]);
}

#[test]
fn undo_run_same_file_detects_conflict_then_restores_in_order() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "shared.txt", "v1");

    let run_a = engine.begin_run(&project, None, "opencode/backend", None).unwrap();
    write(&project, "shared.txt", "v2");
    engine.end_run(&run_a.id).unwrap();

    let run_b = engine.begin_run(&project, None, "opencode/ui", None).unwrap();
    write(&project, "shared.txt", "v3");
    engine.end_run(&run_b.id).unwrap();

    // Undo A now conflicts because B changed the same file afterwards.
    let scope_a = RestoreScope::UndoRun { run_id: run_a.id.clone() };
    let conflicts = expect_conflicts(engine.restore(&project, 0, &scope_a, false).unwrap());
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].rel_path, "shared.txt");
    assert_eq!(conflicts[0].current_hash, Some(blake3::hash(b"v3").to_hex().to_string()));
    assert_eq!(conflicts[0].expected_hash, Some(blake3::hash(b"v2").to_hex().to_string()));
    assert_eq!(read(&project, "shared.txt"), "v3", "konflik tidak boleh mengubah disk");

    // Undo B first: current == B's after hash, restores to B's baseline (v2).
    let scope_b = RestoreScope::UndoRun { run_id: run_b.id.clone() };
    let result_b = expect_restored(engine.restore(&project, 0, &scope_b, false).unwrap());
    assert_eq!(read(&project, "shared.txt"), "v2");
    assert_eq!(result_b.restored_files, vec!["shared.txt".to_string()]);

    // Now undo A is conflict-free and returns to v1.
    let result_a = expect_restored(engine.restore(&project, 0, &scope_a, false).unwrap());
    assert_eq!(read(&project, "shared.txt"), "v1");
    assert_eq!(result_a.restored_files, vec!["shared.txt".to_string()]);
}

#[test]
fn undo_run_force_overwrites_conflicts() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "shared.txt", "v1");
    let run_a = engine.begin_run(&project, None, "opencode/backend", None).unwrap();
    write(&project, "shared.txt", "v2");
    engine.end_run(&run_a.id).unwrap();
    let run_b = engine.begin_run(&project, None, "opencode/ui", None).unwrap();
    write(&project, "shared.txt", "v3");
    engine.end_run(&run_b.id).unwrap();

    let scope_a = RestoreScope::UndoRun { run_id: run_a.id };
    assert!(matches!(
        engine.restore(&project, 0, &scope_a, false).unwrap(),
        RestoreOutcome::Conflicts(_)
    ));
    let result = expect_restored(engine.restore(&project, 0, &scope_a, true).unwrap());
    assert_eq!(read(&project, "shared.txt"), "v1");
    assert_eq!(result.restored_files, vec!["shared.txt".to_string()]);
}

#[test]
fn path_traversal_is_rejected() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "a.txt", "a1");
    let tmp_root = project.parent().unwrap().to_path_buf();
    write(&tmp_root, "outside.txt", "keep-me");
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();

    assert!(matches!(safe_join(&project, "../outside.txt"), Err(CoreError::UnsafePath(_))));
    assert!(matches!(safe_join(&project, "/etc/passwd"), Err(CoreError::UnsafePath(_))));
    assert!(matches!(safe_join(&project, "a/../../outside.txt"), Err(CoreError::UnsafePath(_))));
    assert!(safe_join(&project, "nested/file.txt").is_ok());

    let scope = RestoreScope::OnlyFiles {
        rel_paths: vec![PathBuf::from("../outside.txt")],
    };
    let err = engine.restore(&project, s1.id, &scope, false).unwrap_err();
    assert!(matches!(err, CoreError::UnsafePath(_)));
    assert_eq!(read(&tmp_root, "outside.txt"), "keep-me");

    let abs_scope = RestoreScope::OnlyFiles {
        rel_paths: vec![project.join("a.txt")],
    };
    let err = engine.restore(&project, s1.id, &abs_scope, false).unwrap_err();
    assert!(matches!(err, CoreError::UnsafePath(_)));
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed_or_tracked() {
    use std::os::unix::fs::symlink;
    let (_tmp, _data, project, mut engine) = setup();
    let outside_dir = TempDir::new().unwrap();
    fs::write(outside_dir.path().join("secret.txt"), "outside-secret").unwrap();
    write(&project, "inside.txt", "inside-v1");
    symlink(
        outside_dir.path().join("secret.txt"),
        project.join("link.txt"),
    )
    .unwrap();
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    let manifest: Vec<String> = s1.files.iter().map(|f| f.rel_path.clone()).collect();
    assert_eq!(manifest, vec!["inside.txt".to_string()]);
    assert!(!s1.files.iter().any(|f| f.rel_path == "link.txt"));

    write(&project, "inside.txt", "inside-v2");
    engine.restore(&project, s1.id, &RestoreScope::FullProject, false).unwrap();
    assert_eq!(read(&project, "inside.txt"), "inside-v1");
    assert_eq!(
        fs::read_to_string(outside_dir.path().join("secret.txt")).unwrap(),
        "outside-secret",
        "restore tidak boleh menembus symlink"
    );
}

#[cfg(unix)]
#[test]
fn executable_bit_is_preserved_on_restore() {
    use std::os::unix::fs::PermissionsExt;
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "run.sh", "#!/bin/sh\necho hi\n");
    fs::set_permissions(project.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    assert!(s1.files[0].is_executable);
    // Change content and drop the executable bit.
    write(&project, "run.sh", "#!/bin/sh\necho bye\n");
    fs::set_permissions(project.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    let s2 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    assert!(!s2.files[0].is_executable);

    engine.restore(&project, s1.id, &RestoreScope::FullProject, false).unwrap();
    assert_eq!(read(&project, "run.sh"), "#!/bin/sh\necho hi\n");
    let mode = fs::metadata(project.join("run.sh")).unwrap().permissions().mode();
    assert_ne!(mode & 0o111, 0, "bit eksekusi harus dipulihkan");
}

#[test]
fn snapshot_diff_separates_text_and_binary_files() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "notes.txt", "hello\nworld\n");
    fs::write(project.join("data.bin"), [0u8, 1, 2, 3, 4]).unwrap();
    engine.create_checkpoint(&project, "manual", Some("awal"), None).unwrap();

    write(&project, "notes.txt", "hello\nthere\n");
    fs::write(project.join("data.bin"), [0u8, 1, 9, 9, 9]).unwrap();
    let s2 = engine.create_checkpoint(&project, "manual", None, None).unwrap();

    let diff = engine.get_snapshot_diff(&project, s2.id).unwrap();
    assert_eq!(diff.snapshot_id, s2.id);
    assert!(diff.previous_snapshot_id.is_some());
    let text = diff.files.iter().find(|f| f.rel_path == "notes.txt").unwrap();
    assert!(!text.is_binary);
    assert!(text.diff.contains("-world"));
    assert!(text.diff.contains("+there"));
    assert_eq!(text.change, FileChangeKind::Modified);

    let binary = diff.files.iter().find(|f| f.rel_path == "data.bin").unwrap();
    assert!(binary.is_binary);
    assert_eq!(binary.diff, "Binary file changed");
}

#[test]
fn large_files_are_skipped_by_size_limit() {
    let (_tmp, _data, project, mut engine) = setup_with(|cfg| {
        cfg.max_file_size_bytes = 128;
    });
    write(&project, "small.txt", "tiny");
    fs::write(project.join("huge.bin"), vec![b'x'; 10_000]).unwrap();
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    let manifest: Vec<String> = s1.files.iter().map(|f| f.rel_path.clone()).collect();
    assert_eq!(manifest, vec!["small.txt".to_string()]);

    // Writing to an oversized file does not create a snapshot diff.
    fs::write(project.join("huge.bin"), vec![b'y'; 10_000]).unwrap();
    assert!(engine.create_watcher_checkpoint(&s1.project_id).unwrap().is_none());
}

#[test]
fn watcher_batches_bursts_and_restore_does_not_feedback_loop() {
    let (_tmp, _data, project, mut engine) = setup_with(|cfg| {
        cfg.quiet_period_ms = 180;
        cfg.max_wait_ms = 600;
        cfg.restore_pause_ms = 80;
    });
    write(&project, "app.txt", "v1");
    let baseline = engine.create_checkpoint(&project, "manual", Some("awal"), None).unwrap();

    let paused = Arc::new(AtomicBool::new(false));
    let last_activity = Arc::new(AtomicI64::new(0));
    let (tx_flush, rx_flush) = mpsc::channel::<Vec<String>>();
    let mut handle = spawn_watcher(
        project.clone(),
        engine.config().clone(),
        paused.clone(),
        last_activity.clone(),
        Arc::new(move |paths| {
            let _ = tx_flush.send(paths);
        }),
        Arc::new(|err| eprintln!("watcher error: {err}")),
    )
    .unwrap();

    // Burst of edits within the quiet window -> exactly one flush message.
    write(&project, "app.txt", "v2");
    write(&project, "extra1.txt", "one");
    write(&project, "extra2.txt", "two");

    let first = rx_flush
        .recv_timeout(Duration::from_secs(5))
        .expect("watcher harus flush setelah quiet period");
    assert!(first.iter().any(|p| p == "app.txt"));
    // Give the watcher a moment; there must not be a second flush for the same burst.
    std::thread::sleep(Duration::from_millis(120));
    assert!(rx_flush.try_recv().is_err());
    assert!(last_activity.load(std::sync::atomic::Ordering::SeqCst) > 0);

    let watcher_snap = engine
        .create_watcher_checkpoint(&baseline.project_id)
        .unwrap()
        .expect("perubahan harus menghasilkan snapshot");
    assert_eq!(watcher_snap.source, "watcher");
    assert_eq!(watcher_snap.changed_count, 3);
    assert_eq!(watcher_snap.files.len(), 3);

    // Restore to the baseline while the watcher is paused (anti feedback-loop).
    paused.store(true, std::sync::atomic::Ordering::SeqCst);
    let result = expect_restored(
        engine
            .restore(&project, baseline.id, &RestoreScope::FullProject, false)
            .unwrap(),
    );
    assert!(result.safety_backup_id.is_some());
    // Longer than quiet_period: if events leaked, a flush would arrive now.
    std::thread::sleep(Duration::from_millis(450));
    assert!(
        rx_flush.try_recv().is_err(),
        "restore tidak boleh memicu flush watcher"
    );
    paused.store(false, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rx_flush.try_recv().is_err());
    handle.stop();

    // No extra watcher snapshot should exist after restore: baseline, watcher,
    // safety backup, post-restore snapshot.
    let snaps = engine.list_snapshots(&project, 20).unwrap();
    assert_eq!(snaps.len(), 4);
    assert_eq!(snaps.iter().filter(|s| s.source == "watcher").count(), 1);
    assert_eq!(read(&project, "app.txt"), "v1");
    assert!(!project.join("extra1.txt").exists());
}

#[test]
fn watcher_skips_ignored_and_oversized_paths() {
    let (tmp, _data, project, mut engine) = setup_with(|cfg| {
        cfg.quiet_period_ms = 150;
        cfg.max_wait_ms = 400;
        cfg.max_file_size_bytes = 64;
    });
    let _ = tmp;
    write(&project, ".gitignore", "ignored.log\n");
    let baseline = engine.create_checkpoint(&project, "manual", None, None).unwrap();

    let paused = Arc::new(AtomicBool::new(false));
    let last_activity = Arc::new(AtomicI64::new(0));
    let (tx_flush, rx_flush) = mpsc::channel::<Vec<String>>();
    let mut handle = spawn_watcher(
        project.clone(),
        engine.config().clone(),
        paused,
        last_activity,
        Arc::new(move |paths| {
            let _ = tx_flush.send(paths);
        }),
        Arc::new(|_| {}),
    )
    .unwrap();

    // Only ignored / hidden / node_modules / oversized writes happen.
    write(&project, ".env", "SECRET=x");
    write(&project, "ignored.log", "noise");
    write(&project, "node_modules/pkg/a.js", "noise");
    fs::write(project.join("huge.bin"), vec![b'z'; 5_000]).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    if let Ok(paths) = rx_flush.try_recv() {
        panic!("event yang diabaikan tidak boleh memicu flush: {paths:?}");
    }
    // Even if flushed, nothing meaningful changed.
    assert!(engine.create_watcher_checkpoint(&baseline.project_id).unwrap().is_none());
    handle.stop();
}

#[test]
fn gc_prunes_old_snapshots_but_keeps_latest_and_labeled() {
    let (_tmp, data, project, mut engine) = setup_with(|cfg| {
        cfg.retention_days = 0;
        cfg.max_project_bytes = 1; // everything beyond protected snapshots is over budget
    });
    write(&project, "note.txt", "versi-1");
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    write(&project, "note.txt", "versi-2");
    let s2 = engine.create_checkpoint(&project, "manual", Some("penting"), None).unwrap();
    write(&project, "note.txt", "versi-3");
    let s3 = engine.create_checkpoint(&project, "manual", None, None).unwrap();

    let project_id = s1.project_id.clone();
    let blob1 = blob_file_path(&data, &project_id, "versi-1");
    let blob2 = blob_file_path(&data, &project_id, "versi-2");
    let blob3 = blob_file_path(&data, &project_id, "versi-3");
    assert!(blob1.is_file() && blob2.is_file() && blob3.is_file());

    let stats = engine.gc().unwrap();
    assert_eq!(stats.snapshots_deleted, 1);
    assert_eq!(stats.blobs_deleted, 1);
    assert!(stats.bytes_reclaimed > 0);

    let remaining = engine.list_snapshots(&project, 20).unwrap();
    let ids: Vec<i64> = remaining.iter().map(|s| s.id).collect();
    assert!(ids.contains(&s2.id), "snapshot berlabel manual harus dipertahankan");
    assert!(ids.contains(&s3.id), "snapshot terbaru harus dipertahankan");
    assert!(!ids.contains(&s1.id), "snapshot lama tanpa label harus dipangkas");
    assert!(!blob1.exists(), "blob yatim harus dihapus");
    assert!(blob2.is_file() && blob3.is_file());
}

#[test]
fn pinned_snapshot_survives_gc_without_label_and_can_be_unpinned() {
    let (_tmp, _data, project, mut engine) = setup_with(|cfg| {
        cfg.retention_days = 0;
        cfg.max_project_bytes = 1;
    });
    write(&project, "note.txt", "versi-1");
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    write(&project, "note.txt", "versi-2");
    let s2 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    write(&project, "note.txt", "versi-3");
    let s3 = engine.create_checkpoint(&project, "manual", None, None).unwrap();

    let pinned = engine.set_snapshot_pinned(&project, s1.id, true).unwrap();
    assert!(pinned.pinned);
    assert!(pinned.label.is_none());
    assert_eq!(pinned.changes.len(), 1);

    let stats = engine.gc().unwrap();
    assert_eq!(stats.snapshots_deleted, 1);
    let ids: Vec<i64> = engine
        .list_snapshots(&project, 20)
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert!(ids.contains(&s1.id), "snapshot yang disimpan permanen harus dilindungi GC");
    assert!(!ids.contains(&s2.id), "snapshot lama tanpa label dan tidak disimpan harus dipangkas");
    assert!(ids.contains(&s3.id), "snapshot terbaru harus dipertahankan");

    let unpinned = engine.set_snapshot_pinned(&project, s1.id, false).unwrap();
    assert!(!unpinned.pinned);
    let stats = engine.gc().unwrap();
    assert_eq!(stats.snapshots_deleted, 1);
    let remaining: Vec<i64> = engine
        .list_snapshots(&project, 20)
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert!(!remaining.contains(&s1.id), "setelah dilepas, snapshot lama boleh dipangkas");
}

#[test]
fn label_can_be_set_and_cleared_on_existing_snapshots() {
    let (_tmp, _data, project, mut engine) = setup();
    write(&project, "a.txt", "v1");
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    assert!(s1.label.is_none());

    let labeled = engine
        .set_snapshot_label(&project, s1.id, Some("  Arsip sebelum redesign  "))
        .unwrap();
    assert_eq!(labeled.label.as_deref(), Some("Arsip sebelum redesign"));
    let listed = engine.list_snapshots(&project, 10).unwrap();
    assert_eq!(listed[0].label.as_deref(), Some("Arsip sebelum redesign"));

    // Whitespace-only labels clear the label.
    let cleared = engine.set_snapshot_label(&project, s1.id, Some("   ")).unwrap();
    assert!(cleared.label.is_none());

    let missing = engine.set_snapshot_label(&project, 9999, Some("x")).unwrap_err();
    assert!(matches!(missing, CoreError::SnapshotNotFound(9999)));
    let missing_pin = engine.set_snapshot_pinned(&project, 9999, true).unwrap_err();
    assert!(matches!(missing_pin, CoreError::SnapshotNotFound(9999)));
}

#[test]
fn gc_removes_orphan_blobs_left_without_snapshots() {
    let (_tmp, data, project, mut engine) = setup_with(|cfg| {
        cfg.retention_days = 0;
        cfg.max_project_bytes = 0;
    });
    write(&project, "a.txt", "alpha");
    let s1 = engine.create_checkpoint(&project, "manual", None, None).unwrap();
    let project_id = s1.project_id.clone();
    let orphan = data
        .join("projects")
        .join(&project_id)
        .join("blobs")
        .join("ab")
        .join("ab".repeat(32));
    fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    fs::write(&orphan, b"not-referenced").unwrap();

    let stats = engine.gc().unwrap();
    assert_eq!(stats.snapshots_deleted, 0);
    assert_eq!(stats.blobs_deleted, 1);
    assert!(!orphan.exists());
    assert!(blob_file_path(&data, &project_id, "alpha").is_file());
}
