//! Filesystem watcher, ignore filtering and the smart burst debouncer.

use crate::config::{EngineConfig, HARD_IGNORED_DIRS};
use crate::CoreError;

/// Internal Snapback folders that stay ignored even when hidden-folder
/// watching is enabled (they must never be captured or restored).
pub const ALWAYS_IGNORED_DIRS: &[&str] = &[".snapback", ".snapback-trash"];
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::WalkBuilder;
use notify::{Config as NotifyConfig, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Max time to block on the notify channel before re-checking the stop flag.
const POLL_SLICE: Duration = Duration::from_millis(200);

/// Normalize a relative path to forward slashes without leading `./`.
pub fn normalize_rel_path(path: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// True when a relative path must never be tracked under the given hidden
/// policy. By default hidden files/folders are skipped; with `include_hidden`
/// dot-prefixed paths (e.g. `.git`, `.github`, `.vscode`) are allowed except
/// Snapback's own internal folders. Non-hidden hard-ignored build dirs stay
/// excluded in both modes.
pub fn is_ignored_rel_path_with(rel_path: &str, include_hidden: bool) -> bool {
    for segment in rel_path.split(['/', '\\']) {
        if segment.is_empty() {
            continue;
        }
        if ALWAYS_IGNORED_DIRS.contains(&segment) {
            return true;
        }
        if segment.starts_with('.') {
            if include_hidden {
                continue;
            }
            return true;
        }
        if HARD_IGNORED_DIRS.contains(&segment) {
            return true;
        }
    }
    false
}

/// True when a relative path must never be tracked (hidden files, hard-ignored
/// dirs) with the default hidden-off policy.
pub fn is_ignored_rel_path(rel_path: &str) -> bool {
    is_ignored_rel_path_with(rel_path, false)
}

/// Smart burst debouncer: flush when quiet for `quiet_period` OR when `max_wait`
/// has elapsed since the first pending event (prevents infinite waiting).
#[derive(Debug, Clone)]
pub struct BurstDebouncer {
    quiet_period: Duration,
    max_wait: Duration,
    first_event: Option<Instant>,
    last_event: Option<Instant>,
    pending: BTreeSet<String>,
}

impl BurstDebouncer {
    pub fn new(quiet_period: Duration, max_wait: Duration) -> Self {
        Self {
            quiet_period,
            max_wait,
            first_event: None,
            last_event: None,
            pending: BTreeSet::new(),
        }
    }

    pub fn record(&mut self, path: impl Into<String>, now: Instant) {
        if self.first_event.is_none() {
            self.first_event = Some(now);
        }
        self.last_event = Some(now);
        self.pending.insert(path.into());
    }

    pub fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn deadline(&self) -> Option<Instant> {
        let first = self.first_event?;
        let last = self.last_event?;
        Some(std::cmp::min(
            first.checked_add(self.max_wait)?,
            last.checked_add(self.quiet_period)?,
        ))
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.deadline().map(|d| now >= d).unwrap_or(false)
    }

    /// Drain pending paths if the burst is due.
    pub fn take_if_due(&mut self, now: Instant) -> Option<Vec<String>> {
        if self.is_due(now) {
            self.first_event = None;
            self.last_event = None;
            Some(std::mem::take(&mut self.pending).into_iter().collect())
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.first_event = None;
        self.last_event = None;
        self.pending.clear();
    }
}

/// A file discovered by [`scan_project`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub size_bytes: u64,
    pub is_executable: bool,
}

/// Walk a project respecting hard ignores, `.gitignore` and size limits.
///
/// Symlinks are never followed and are skipped entirely. Hidden files
/// (including `.env`, `.git`) are skipped by default.
pub fn scan_project(root: &Path, config: &EngineConfig) -> Result<Vec<ScannedFile>, CoreError> {
    scan_project_with(root, config, false)
}

/// Like [`scan_project`], optionally including hidden files/folders (e.g.
/// `.git`, `.github`, `.vscode`) while still excluding Snapback's internal
/// folders and non-hidden build dirs.
pub fn scan_project_with(
    root: &Path,
    config: &EngineConfig,
    include_hidden: bool,
) -> Result<Vec<ScannedFile>, CoreError> {
    let root = root.to_path_buf();
    let filter_root = root.clone();
    let max_size = config.max_file_size_bytes;

    let mut builder = WalkBuilder::new(&root);
    builder
        .hidden(!include_hidden)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .parents(true)
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |entry| {
            if entry.path() == filter_root {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            if ALWAYS_IGNORED_DIRS.contains(&name.as_ref()) {
                return false;
            }
            if name.starts_with('.') {
                if !include_hidden {
                    return false;
                }
            } else if HARD_IGNORED_DIRS.contains(&name.as_ref()) {
                return false;
            }
            // Never follow or track symlinks.
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(false) {
                return false;
            }
            true
        });

    let mut files = Vec::new();
    for result in builder.build() {
        let entry = match result {
            Ok(entry) => entry,
            Err(err) => {
                tracing::debug!(%err, "lewati entri yang tidak dapat dibaca saat scan");
                continue;
            }
        };
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() || file_type.is_symlink() {
            continue;
        }
        let abs_path = entry.path().to_path_buf();
        let Ok(rel) = abs_path.strip_prefix(&root) else {
            continue;
        };
        let Some(rel_path) = normalize_rel_path(rel) else {
            continue;
        };
        if is_ignored_rel_path_with(&rel_path, include_hidden) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(err) => {
                tracing::debug!(%err, path = %abs_path.display(), "lewati file tanpa metadata");
                continue;
            }
        };
        let size_bytes = meta.len();
        if size_bytes > max_size {
            continue;
        }
        let is_executable = is_executable_metadata(&meta);
        files.push(ScannedFile {
            rel_path,
            abs_path,
            size_bytes,
            is_executable,
        });
    }
    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(files)
}

pub fn is_executable_metadata(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// A running watcher thread. Dropping (or calling [`WatchHandle::stop`])
/// stops it and joins the thread.
pub struct WatchHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl WatchHandle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Options controlling what the recursive file watcher observes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchOptions {
    /// Also watch hidden files/folders (`.git`, `.github`, `.vscode`, ...).
    pub include_hidden: bool,
}

/// Start watching `root` recursively with the default (hidden ignored) policy.
///
/// The watcher ignores hidden files/hard-ignored dirs and batches edit bursts
/// with [`BurstDebouncer`], invoking `on_flush` with changed relative paths.
/// While `paused` is true (restore in progress) events are dropped so restores
/// never trigger feedback snapshots.
pub fn spawn_watcher(
    root: PathBuf,
    config: EngineConfig,
    paused: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicI64>,
    on_flush: Arc<dyn Fn(Vec<String>) + Send + Sync>,
    on_error: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<WatchHandle, CoreError> {
    spawn_watcher_with_options(
        root,
        config,
        paused,
        last_activity_ms,
        WatchOptions::default(),
        on_flush,
        on_error,
    )
}

/// Start watching `root` recursively using explicit [`WatchOptions`].
#[allow(clippy::too_many_arguments)]
pub fn spawn_watcher_with_options(
    root: PathBuf,
    config: EngineConfig,
    paused: Arc<AtomicBool>,
    last_activity_ms: Arc<AtomicI64>,
    options: WatchOptions,
    on_flush: Arc<dyn Fn(Vec<String>) + Send + Sync>,
    on_error: Arc<dyn Fn(String) + Send + Sync>,
) -> Result<WatchHandle, CoreError> {
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = RecommendedWatcher::new(
        move |res| {
            let _ = tx.send(res);
        },
        NotifyConfig::default(),
    )
    .map_err(|err| CoreError::Invalid(format!("gagal membuat file watcher: {err}")))?;

    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|err| CoreError::Invalid(format!("gagal memantau {}: {err}", root.display())))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let include_hidden = options.include_hidden;
    let max_file_size = config.max_file_size_bytes;
    let quiet_period = config.quiet_period();
    let max_wait = config.max_wait();
    let root_for_thread = root.clone();
    let gitignore = build_root_gitignore(&root_for_thread);

    let thread = thread::Builder::new()
        .name(format!("snapback-watch-{}", short_hash(&root.to_string_lossy())))
        .spawn(move || {
            // Keep the watcher alive for the whole lifetime of this thread.
            let _watcher = watcher;
            let mut debouncer = BurstDebouncer::new(quiet_period, max_wait);

            loop {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let now = Instant::now();
                let wait = match debouncer.deadline() {
                    Some(deadline) => deadline
                        .saturating_duration_since(now)
                        .min(POLL_SLICE),
                    None => POLL_SLICE,
                };

                match rx.recv_timeout(wait) {
                    Ok(Ok(event)) => {
                        if paused.load(Ordering::SeqCst) {
                            continue;
                        }
                        if !is_content_event(&event.kind) {
                            continue;
                        }
                        let mut relevant = false;
                        let event_now = Instant::now();
                        for path in &event.paths {
                            let Ok(rel) = path.strip_prefix(&root_for_thread) else {
                                continue;
                            };
                            let Some(rel_path) = normalize_rel_path(rel) else {
                                continue;
                            };
                            if is_ignored_rel_path_with(&rel_path, include_hidden)
                                || is_gitignored(&gitignore, path, &root_for_thread)
                            {
                                continue;
                            }
                            // Skip oversized files, but still react to removals.
                            if let Ok(meta) = std::fs::symlink_metadata(path) {
                                if meta.file_type().is_symlink() {
                                    continue;
                                }
                                if meta.is_file() && meta.len() > max_file_size {
                                    continue;
                                }
                            }
                            debouncer.record(rel_path, event_now);
                            relevant = true;
                        }
                        if relevant {
                            last_activity_ms.store(crate::db::now_ms(), Ordering::SeqCst);
                        }
                    }
                    Ok(Err(err)) => {
                        on_error(format!("watcher error: {err}"));
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }

                let due_now = Instant::now();
                if let Some(paths) = debouncer.take_if_due(due_now) {
                    if paused.load(Ordering::SeqCst) {
                        // Restore in progress: drop our own filesystem events.
                        continue;
                    }
                    if !paths.is_empty() {
                        on_flush(paths);
                    }
                }
            }
        })
        .map_err(|err| CoreError::Invalid(format!("gagal menjalankan thread watcher: {err}")))?;

    Ok(WatchHandle {
        stop,
        thread: Some(thread),
    })
}

fn is_content_event(kind: &EventKind) -> bool {
    !matches!(kind, EventKind::Access(_))
}

/// Build a matcher for the project's root `.gitignore` (and `.git/info/exclude`)
/// so ignored writes never even schedule a checkpoint flush.
fn build_root_gitignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let gitignore = root.join(".gitignore");
    if gitignore.is_file() {
        let _ = builder.add(&gitignore);
    }
    let exclude = root.join(".git").join("info").join("exclude");
    if exclude.is_file() {
        let _ = builder.add(&exclude);
    }
    builder
        .build()
        .unwrap_or_else(|_| GitignoreBuilder::new(root).build().unwrap_or_else(|_| Gitignore::empty()))
}

fn is_gitignored(matcher: &Gitignore, path: &Path, root: &Path) -> bool {
    if matcher.is_empty() || !path.starts_with(root) {
        return false;
    }
    matcher.matched_path_or_any_parents(path, false).is_ignore()
}

fn short_hash(input: &str) -> String {
    let hash = blake3::hash(input.as_bytes()).to_hex().to_string();
    hash[..8].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debouncer_waits_for_quiet_period() {
        let start = Instant::now();
        let mut d = BurstDebouncer::new(Duration::from_millis(2500), Duration::from_millis(10_000));
        d.record("a.ts", start);
        d.record("b.ts", start + Duration::from_millis(1000));
        assert!(!d.is_due(start + Duration::from_millis(3000)));
        assert!(d.is_due(start + Duration::from_millis(3500)));
        let paths = d.take_if_due(start + Duration::from_millis(3500)).unwrap();
        assert_eq!(paths, vec!["a.ts".to_string(), "b.ts".to_string()]);
        assert!(!d.is_pending());
    }

    #[test]
    fn debouncer_flushes_at_max_wait_under_continuous_edits() {
        let start = Instant::now();
        let mut d = BurstDebouncer::new(Duration::from_millis(2500), Duration::from_millis(10_000));
        let mut t = start;
        for i in 0..10 {
            d.record(format!("file{i}.ts"), t);
            t += Duration::from_millis(1200);
        }
        // Last event at start+10800ms; quiet deadline would be +13300ms, but max_wait
        // from the first event (+10000ms) wins.
        let at_max_wait = start + Duration::from_millis(10_000);
        assert!(d.is_due(at_max_wait));
        let paths = d.take_if_due(at_max_wait).unwrap();
        assert_eq!(paths.len(), 10);
    }

    #[test]
    fn ignores_hidden_and_build_dirs() {
        assert!(is_ignored_rel_path(".env"));
        assert!(is_ignored_rel_path(".git/config"));
        assert!(is_ignored_rel_path("node_modules/react/index.js"));
        assert!(is_ignored_rel_path("target/debug/app"));
        assert!(is_ignored_rel_path("src/.cache/x"));
        assert!(!is_ignored_rel_path("src/main.tsx"));
        assert!(!is_ignored_rel_path("api/routes/users.rs"));
    }

    #[test]
    fn hidden_opt_in_allows_dot_paths_but_keeps_internal_and_build_ignores() {
        assert!(is_ignored_rel_path_with(".git/config", false));
        assert!(!is_ignored_rel_path_with(".git/config", true));
        assert!(!is_ignored_rel_path_with(".github/workflows/ci.yml", true));
        assert!(!is_ignored_rel_path_with(".vscode/settings.json", true));
        assert!(is_ignored_rel_path_with(".snapback/blob", true));
        assert!(is_ignored_rel_path_with("sub/.snapback-trash/x", true));
        assert!(is_ignored_rel_path_with("node_modules/react/index.js", true));
        assert!(is_ignored_rel_path_with("target/debug/app", true));
        assert!(is_ignored_rel_path_with("dist/bundle.js", true));
        assert!(!is_ignored_rel_path_with("src/main.tsx", true));
    }

    #[test]
    fn scan_project_includes_hidden_only_when_enabled() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
        std::fs::create_dir_all(root.join(".snapback")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        std::fs::write(root.join(".github/workflows/ci.yml"), "name: ci").unwrap();
        std::fs::write(root.join(".snapback/internal"), "x").unwrap();
        std::fs::write(root.join("node_modules/pkg/index.js"), "x").unwrap();
        let config = EngineConfig::default();

        let default_paths: Vec<String> = scan_project(root, &config)
            .unwrap()
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        assert_eq!(default_paths, vec!["src/main.rs".to_string()]);

        let hidden_paths: Vec<String> = scan_project_with(root, &config, true)
            .unwrap()
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        assert_eq!(
            hidden_paths,
            vec![
                ".env".to_string(),
                ".github/workflows/ci.yml".to_string(),
                "src/main.rs".to_string()
            ]
        );
    }
}
