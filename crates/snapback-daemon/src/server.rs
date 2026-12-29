//! The Snapback daemon: IPC server, per-project watcher states and request routing.

use crate::paths::{acquire_daemon_lock, cleanup_stale_socket, socket_name, LockOutcome};
use interprocess::local_socket::{
    tokio::{prelude::*, Stream as IpcStream},
    ListenerOptions,
};
use snapback_core::db::now_ms;
use snapback_core::engine::root_key;
use snapback_core::git::{self, BranchObservation};
use snapback_core::watcher::{spawn_watcher_with_options, WatchHandle, WatchOptions};
use snapback_core::{CoreError, Engine, RestoreOutcome};
use snapback_protocol::{
    BranchEvent, DaemonEvent, DaemonRequest, DaemonResponse, GitStatus, ProjectInfo, RunInfo,
    Snapshot, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, Notify};

/// Maximum number of events buffered per subscriber before it is marked lagged.
const EVENT_CHANNEL_CAPACITY: usize = 512;

pub enum InternalMsg {
    WatcherFlush { project_id: String },
    WatcherError { project_id: String, message: String },
}

/// Per-project runtime state. Project-specific (never global) so many projects
/// and agents can be watched concurrently without interfering with each other.
pub struct ProjectState {
    pub project_id: String,
    pub root_path: PathBuf,
    pub paused: Arc<AtomicBool>,
    pub last_activity: Arc<AtomicI64>,
    watched: AtomicBool,
    active_agent: Mutex<Option<String>>,
    watcher: Mutex<Option<WatchHandle>>,
    branch_seen: Mutex<Option<BranchObservation>>,
}

impl ProjectState {
    fn new(project_id: &str, root_path: &Path) -> Self {
        Self {
            project_id: project_id.to_string(),
            root_path: root_path.to_path_buf(),
            paused: Arc::new(AtomicBool::new(false)),
            last_activity: Arc::new(AtomicI64::new(0)),
            watched: AtomicBool::new(false),
            active_agent: Mutex::new(None),
            watcher: Mutex::new(None),
            branch_seen: Mutex::new(None),
        }
    }
}

pub struct Daemon {
    engine: Arc<Mutex<Engine>>,
    data_dir: PathBuf,
    projects: RwLock<HashMap<String, Arc<ProjectState>>>,
    events: broadcast::Sender<DaemonEvent>,
    internal_tx: mpsc::UnboundedSender<InternalMsg>,
}

fn lock_engine(engine: &Mutex<Engine>) -> MutexGuard<'_, Engine> {
    engine.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn run_blocking<F, T>(task: F) -> Result<T, CoreError>
where
    F: FnOnce() -> Result<T, CoreError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(task).await {
        Ok(result) => result,
        Err(join_err) => Err(CoreError::Invalid(format!(
            "tugas latar belakang gagal: {join_err}"
        ))),
    }
}

impl Daemon {
    pub fn new(
        engine: Engine,
        data_dir: PathBuf,
        events: broadcast::Sender<DaemonEvent>,
        internal_tx: mpsc::UnboundedSender<InternalMsg>,
    ) -> Self {
        Self {
            engine: Arc::new(Mutex::new(engine)),
            data_dir,
            projects: RwLock::new(HashMap::new()),
            events,
            internal_tx,
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DaemonEvent> {
        self.events.subscribe()
    }

    fn config_snapshot(&self) -> snapback_core::EngineConfig {
        lock_engine(&self.engine).config().clone()
    }

    fn publish(&self, event: DaemonEvent) {
        let _ = self.events.send(event);
    }

    fn get_state(&self, project_id: &str) -> Option<Arc<ProjectState>> {
        self.projects
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(project_id)
            .cloned()
    }

    fn get_or_create_state(&self, project_id: &str, root_path: &Path) -> Arc<ProjectState> {
        if let Some(state) = self.get_state(project_id) {
            return state;
        }
        let mut map = self.projects.write().unwrap_or_else(|p| p.into_inner());
        map.entry(project_id.to_string())
            .or_insert_with(|| Arc::new(ProjectState::new(project_id, root_path)))
            .clone()
    }

    fn apply_runtime(&self, project: &mut ProjectInfo) {
        if let Some(state) = self.get_state(&project.id) {
            project.watched = state.watched.load(Ordering::SeqCst);
            project.active_agent = lock_mutex(&state.active_agent).clone();
            let last = state.last_activity.load(Ordering::SeqCst);
            if last > 0 {
                project.last_activity_ms = Some(last);
            }
        }
    }

    async fn hydrated_projects(&self, include_deleted: bool) -> Result<Vec<ProjectInfo>, CoreError> {
        let engine = Arc::clone(&self.engine);
        let mut projects = run_blocking(move || {
            let eng = lock_engine(&engine);
            eng.list_projects_with_deleted(include_deleted)
        })
        .await?;
        for project in projects.iter_mut() {
            self.apply_runtime(project);
        }
        Ok(projects)
    }

    async fn publish_projects_changed(&self) {
        match self.hydrated_projects(false).await {
            Ok(projects) => self.publish(DaemonEvent::ProjectsChanged { projects }),
            Err(err) => tracing::warn!(%err, "gagal memuat daftar project untuk event"),
        }
    }

    fn sync_branch_seen(&self, project_id: &str, status: &GitStatus) {
        if let Some(state) = self.get_state(project_id) {
            if !status.is_repo {
                *lock_mutex(&state.branch_seen) = None;
            } else {
                *lock_mutex(&state.branch_seen) =
                    Some(BranchObservation::from_status(status));
            }
        }
    }

    fn publish_branch_updates(&self, root_path: &str, status: GitStatus, events: Vec<BranchEvent>) {
        for event in events {
            self.publish(DaemonEvent::BranchEventCreated {
                root_path: root_path.to_string(),
                branch_event: event,
            });
        }
        self.publish(DaemonEvent::BranchStatusChanged {
            root_path: root_path.to_string(),
            status,
        });
    }

    /// Re-establish watchers for every active project when the daemon starts
    /// (for example right after boot): runtime watch state is in-memory only,
    /// so without this a hidden/background start would record nothing until a
    /// project row is touched again.
    pub async fn auto_watch_projects(self: &Arc<Self>) {
        let projects = match self.hydrated_projects(false).await {
            Ok(projects) => projects,
            Err(err) => {
                tracing::warn!(%err, "gagal memuat project untuk auto-watch");
                return;
            }
        };
        for project in projects {
            let root = PathBuf::from(&project.root_path);
            if !root.is_dir() {
                continue;
            }
            let response = self
                .handle_request(DaemonRequest::WatchProject { root_path: root })
                .await;
            if let DaemonResponse::Err { message } = response {
                tracing::warn!(
                    project = %project.root_path,
                    %message,
                    "auto-watch project gagal saat daemon mulai"
                );
            }
        }
    }

    /// Spawn the recursive watcher for a project if none is running yet.
    fn spawn_project_watcher(
        &self,
        state: &Arc<ProjectState>,
        root: &Path,
        project_id: &str,
        include_hidden: bool,
    ) -> Result<(), CoreError> {
        let mut guard = lock_mutex(&state.watcher);
        if guard.is_some() {
            return Ok(());
        }
        let config = self.config_snapshot();
        let tx_flush = self.internal_tx.clone();
        let tx_error = self.internal_tx.clone();
        let pid_flush = project_id.to_string();
        let pid_error = project_id.to_string();
        let handle = spawn_watcher_with_options(
            root.to_path_buf(),
            config,
            Arc::clone(&state.paused),
            Arc::clone(&state.last_activity),
            WatchOptions { include_hidden },
            Arc::new(move |_paths| {
                let _ = tx_flush.send(InternalMsg::WatcherFlush {
                    project_id: pid_flush.clone(),
                });
            }),
            Arc::new(move |message| {
                let _ = tx_error.send(InternalMsg::WatcherError {
                    project_id: pid_error.clone(),
                    message,
                });
            }),
        )?;
        *guard = Some(handle);
        Ok(())
    }

    /// Stop any running watcher for a project state.
    async fn stop_project_watcher(&self, state: &Arc<ProjectState>) -> Result<(), CoreError> {
        let old = { lock_mutex(&state.watcher).take() };
        if let Some(mut handle) = old {
            run_blocking(move || {
                handle.stop();
                Ok(())
            })
            .await?;
        }
        Ok(())
    }

    /// Lightweight poll for branch-only actions made outside Snapback (for
    /// example `git switch -c` run directly by an AI agent). Only watched
    /// projects are polled. The initial observation is silent.
    pub async fn poll_branches(self: &Arc<Self>) {
        let states: Vec<Arc<ProjectState>> = self
            .projects
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .cloned()
            .collect();
        for state in states {
            if !state.watched.load(Ordering::SeqCst) || state.paused.load(Ordering::SeqCst) {
                continue;
            }
            let root = state.root_path.clone();
            let project_id = state.project_id.clone();
            let observed = run_blocking(move || {
                let status = git::status(&root);
                if !status.is_repo {
                    return Ok::<_, CoreError>((None, status));
                }
                Some(BranchObservation::from_status(&status))
                    .map(|obs| (Some(obs), status))
                    .ok_or_else(|| CoreError::Invalid("observasi branch gagal".into()))
            })
            .await;
            let Ok((current, status)) = observed else {
                continue;
            };
            let (previous, changed) = {
                let mut seen = lock_mutex(&state.branch_seen);
                let previous = seen.clone();
                let changed = matches!(
                    (&previous, &current),
                    (Some(prev), Some(curr)) if prev != curr
                );
                *seen = current.clone();
                (previous, changed)
            };
            if !changed {
                if previous.is_none() && status.is_repo {
                    self.publish(DaemonEvent::BranchStatusChanged {
                        root_path: state.root_path.to_string_lossy().into_owned(),
                        status,
                    });
                }
                continue;
            }
            let current = current.expect("changed berarti currentada");
            let previous = previous.expect("changed berarti previous ada");
            let engine = Arc::clone(&self.engine);
            let pid = project_id.clone();
            let prev_clone = previous.clone();
            let curr_clone = current.clone();
            let recorded = run_blocking(move || {
                let mut eng = lock_engine(&engine);
                eng.record_observed_branch_change(&pid, &prev_clone, &curr_clone, "git")
            })
            .await;
            match recorded {
                Ok(events) => {
                    let root_path = state.root_path.to_string_lossy().into_owned();
                    for event in &events {
                        self.publish(DaemonEvent::BranchEventCreated {
                            root_path: root_path.clone(),
                            branch_event: event.clone(),
                        });
                    }
                    self.publish(DaemonEvent::BranchStatusChanged {
                        root_path,
                        status,
                    });
                }
                Err(err) => tracing::warn!(%err, "gagal mencatat event branch"),
            }
        }
    }

    fn publish_watcher_error(&self, project_id: &str, message: String) {
        let root_path = self
            .get_state(project_id)
            .map(|s| s.root_path.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.publish(DaemonEvent::WatcherError {
            root_path,
            message,
        });
    }

    async fn handle_internal(&self, message: InternalMsg) {
        match message {
            InternalMsg::WatcherFlush { project_id } => {
                let Some(state) = self.get_state(&project_id) else {
                    return;
                };
                if state.paused.load(Ordering::SeqCst) {
                    return;
                }
                let engine = Arc::clone(&self.engine);
                let pid = project_id.clone();
                let result = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.create_watcher_checkpoint(&pid)?;
                    let Some(snapshot) = snapshot else {
                        return Ok::<_, CoreError>(None);
                    };
                    let root_path = eng
                        .project_by_id(&pid)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok(Some((root_path, snapshot)))
                })
                .await;

                match result {
                    Ok(Some((root_path, snapshot))) => {
                        self.publish(DaemonEvent::SnapshotCreated {
                            root_path,
                            snapshot,
                        });
                        self.publish_projects_changed().await;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        self.publish_watcher_error(&project_id, format!("gagal membuat snapshot: {err}"));
                    }
                }
            }
            InternalMsg::WatcherError { project_id, message } => {
                self.publish_watcher_error(&project_id, message);
            }
        }
    }

    /// Route one request and always produce a response (never fails the connection).
    pub async fn handle_request(self: &Arc<Self>, request: DaemonRequest) -> DaemonResponse {
        match self.try_handle_request(request).await {
            Ok(response) => response,
            Err(err) => DaemonResponse::err(err.to_string()),
        }
    }

    async fn try_handle_request(self: &Arc<Self>, request: DaemonRequest) -> Result<DaemonResponse, CoreError> {
        match request {
            DaemonRequest::Ping => Ok(DaemonResponse::ok(serde_json::json!({
                "pong": true,
                "version": env!("CARGO_PKG_VERSION"),
                "protocol": PROTOCOL_VERSION,
                "pid": std::process::id(),
            }))),

            DaemonRequest::Shutdown => Ok(DaemonResponse::ok(serde_json::json!({
                "shutting_down": true,
                "pid": std::process::id(),
            }))),

            DaemonRequest::DaemonStatus => {
                let projects = self.hydrated_projects(false).await?;
                Ok(DaemonResponse::ok(serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "protocol": PROTOCOL_VERSION,
                    "pid": std::process::id(),
                    "data_dir": self.data_dir.to_string_lossy(),
                    "projects": projects,
                })))
            }

            DaemonRequest::ListProjects { include_deleted } => {
                let projects = self.hydrated_projects(include_deleted).await?;
                Ok(DaemonResponse::ok(projects))
            }

            DaemonRequest::RemoveProject {
                root_path,
                permanent,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let project = match run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.resolve_project(&root)
                })
                .await
                {
                    Ok(project) => project,
                    Err(CoreError::ProjectNotFound(_)) => {
                        return Err(CoreError::ProjectNotFound(root_path.to_string_lossy().into_owned()));
                    }
                    Err(err) => return Err(err),
                };

                // Stop watching and drop runtime state first so no poll/flush
                // touches the project while it is being removed.
                let removed = self
                    .projects
                    .write()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&project.id);
                if let Some(state) = removed {
                    state.watched.store(false, Ordering::SeqCst);
                    let watcher_slot = { lock_mutex(&state.watcher).take() };
                    if let Some(mut handle) = watcher_slot {
                        run_blocking(move || {
                            handle.stop();
                            Ok(())
                        })
                        .await?;
                    }
                }

                let engine = Arc::clone(&self.engine);
                let root = PathBuf::from(&project.root_path);
                let result = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.remove_project(&root, permanent)
                })
                .await?;
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(serde_json::json!({
                    "removed": true,
                    "permanent": permanent,
                    "project": result,
                    "user_files_deleted": false,
                })))
            }

            DaemonRequest::RestoreProject { root_path } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.restore_project(&root)
                })
                .await?;
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::WatchProject { root_path } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let mut project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.ensure_project(&root)
                })
                .await?;

                let canonical = PathBuf::from(&project.root_path);
                let state = self.get_or_create_state(&project.id, &canonical);

                self.spawn_project_watcher(
                    &state,
                    &canonical,
                    &project.id,
                    project.watch_hidden,
                )?;
                state.watched.store(true, Ordering::SeqCst);
                project.watched = true;
                project.active_agent = lock_mutex(&state.active_agent).clone();
                let last = state.last_activity.load(Ordering::SeqCst);
                if last > 0 {
                    project.last_activity_ms = Some(last);
                }

                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::RefreshWatch { root_path } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let mut project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.ensure_project(&root)
                })
                .await?;

                let canonical = PathBuf::from(&project.root_path);
                let state = self.get_or_create_state(&project.id, &canonical);
                self.stop_project_watcher(&state).await?;
                if let Err(err) =
                    self.spawn_project_watcher(&state, &canonical, &project.id, project.watch_hidden)
                {
                    state.watched.store(false, Ordering::SeqCst);
                    return Err(err);
                }
                state.watched.store(true, Ordering::SeqCst);

                // Capture any changes made while the watcher was stale/stopped.
                let engine = Arc::clone(&self.engine);
                let pid = project.id.clone();
                let (snapshot, hydrated) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.create_watcher_checkpoint(&pid)?;
                    let hydrated = eng.project_by_id(&pid)?;
                    Ok::<_, CoreError>((snapshot, hydrated))
                })
                .await?;

                if let Some(hydrated) = hydrated {
                    project = hydrated;
                }
                project.watched = true;
                project.active_agent = lock_mutex(&state.active_agent).clone();
                let last = state.last_activity.load(Ordering::SeqCst);
                if last > 0 {
                    project.last_activity_ms = Some(last);
                }

                if let Some(snapshot) = snapshot {
                    self.publish(DaemonEvent::SnapshotCreated {
                        root_path: project.root_path.clone(),
                        snapshot,
                    });
                }
                let git_root = canonical.clone();
                let status = run_blocking(move || Ok::<_, CoreError>(git::status(&git_root))).await?;
                let current = if status.is_repo {
                    Some(BranchObservation::from_status(&status))
                } else {
                    None
                };
                let (previous, changed) = {
                    let mut seen = lock_mutex(&state.branch_seen);
                    let previous = seen.clone();
                    let changed = matches!(
                        (&previous, &current),
                        (Some(prev), Some(curr)) if prev != curr
                    );
                    *seen = current.clone();
                    (previous, changed)
                };
                let recorded = if changed {
                    let previous = previous.expect("changed berarti previous ada");
                    let current = current.expect("changed berarti current ada");
                    let engine = Arc::clone(&self.engine);
                    let pid = project.id.clone();
                    run_blocking(move || {
                        let mut eng = lock_engine(&engine);
                        eng.record_observed_branch_change(&pid, &previous, &current, "git")
                    })
                    .await
                } else {
                    Ok(Vec::new())
                };
                match recorded {
                    Ok(events) => {
                        for event in &events {
                            self.publish(DaemonEvent::BranchEventCreated {
                                root_path: project.root_path.clone(),
                                branch_event: event.clone(),
                            });
                        }
                        if status.is_repo {
                            self.publish(DaemonEvent::BranchStatusChanged {
                                root_path: canonical.to_string_lossy().into_owned(),
                                status,
                            });
                        }
                    }
                    Err(err) => tracing::warn!(%err, "gagal mencatat event branch saat refresh"),
                }
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::SetWatchHidden {
                root_path,
                enabled,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let mut project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.set_watch_hidden(&root, enabled)
                })
                .await?;

                if let Some(state) = self.get_state(&project.id) {
                    if state.watched.load(Ordering::SeqCst) {
                        self.stop_project_watcher(&state).await?;
                        if let Err(err) = self.spawn_project_watcher(
                            &state,
                            Path::new(&project.root_path),
                            &project.id,
                            project.watch_hidden,
                        ) {
                            state.watched.store(false, Ordering::SeqCst);
                            return Err(err);
                        }
                        state.watched.store(true, Ordering::SeqCst);
                    }
                    project.watched = state.watched.load(Ordering::SeqCst);
                    project.active_agent = lock_mutex(&state.active_agent).clone();
                    let last = state.last_activity.load(Ordering::SeqCst);
                    if last > 0 {
                        project.last_activity_ms = Some(last);
                    }
                }

                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::EnsureProject { root_path } => {
                let engine = Arc::clone(&self.engine);
                let mut project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.ensure_project(&root_path)
                })
                .await?;
                let canonical = PathBuf::from(&project.root_path);
                let state = self.get_or_create_state(&project.id, &canonical);
                project.watched = state.watched.load(Ordering::SeqCst);
                project.active_agent = lock_mutex(&state.active_agent).clone();
                let last = state.last_activity.load(Ordering::SeqCst);
                if last > 0 {
                    project.last_activity_ms = Some(last);
                }
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::UnwatchProject { root_path } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let project = match run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.resolve_project(&root)
                })
                .await
                {
                    Ok(project) => project,
                    Err(CoreError::ProjectNotFound(_)) => {
                        return Ok(DaemonResponse::ok(serde_json::json!({ "unwatched": false })));
                    }
                    Err(err) => return Err(err),
                };

                // Keep the runtime state (minus the watcher) so the branch
                // observation baseline survives an unwatch -> refresh cycle
                // and branch-only actions made in between are still recorded.
                if let Some(state) = self.get_state(&project.id) {
                    state.watched.store(false, Ordering::SeqCst);
                    *lock_mutex(&state.active_agent) = None;
                    self.stop_project_watcher(&state).await?;
                }
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(serde_json::json!({
                    "unwatched": true,
                    "root_path": project.root_path,
                })))
            }

            DaemonRequest::SetActiveAgent {
                root_path,
                agent_name,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let mut project = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.ensure_project(&root)
                })
                .await?;
                let canonical = PathBuf::from(&project.root_path);
                let state = self.get_or_create_state(&project.id, &canonical);
                let cleaned = agent_name
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty());
                *lock_mutex(&state.active_agent) = cleaned.clone();
                project.active_agent = cleaned;
                project.watched = state.watched.load(Ordering::SeqCst);
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(project))
            }

            DaemonRequest::CreateCheckpoint {
                root_path,
                source,
                label,
                run_id,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.create_checkpoint(&root, &source, label.as_deref(), run_id.as_deref())?;
                    let root_path = eng
                        .project_by_id(&snapshot.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((snapshot, root_path))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotCreated {
                    root_path: project_root,
                    snapshot: snapshot.clone(),
                });
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(snapshot))
            }

            DaemonRequest::BeginRun {
                root_path,
                parent_run_id,
                actor,
                task_summary,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (run, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let run = eng.begin_run(&root, parent_run_id, &actor, task_summary)?;
                    let root_path = eng
                        .project_by_id(&run.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((run, root_path))
                })
                .await?;
                self.publish(DaemonEvent::RunStarted {
                    root_path: project_root,
                    run: run.clone(),
                });
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(run))
            }

            DaemonRequest::EndRun { run_id } => {
                let engine = Arc::clone(&self.engine);
                let (run, snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let (run, snapshot) = eng.end_run(&run_id)?;
                    let root_path = eng
                        .project_by_id(&run.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((run, snapshot, root_path))
                })
                .await?;
                self.publish(DaemonEvent::RunEnded {
                    root_path: project_root.clone(),
                    run: run.clone(),
                });
                if let Some(snapshot) = snapshot {
                    self.publish(DaemonEvent::SnapshotCreated {
                        root_path: project_root,
                        snapshot,
                    });
                }
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(run))
            }

            DaemonRequest::ListSnapshots { root_path, limit } => {
                let engine = Arc::clone(&self.engine);
                let snapshots: Vec<Snapshot> = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.list_snapshots(&root_path, limit)
                })
                .await?;
                Ok(DaemonResponse::ok(snapshots))
            }

            DaemonRequest::SetSnapshotPinned {
                root_path,
                snapshot_id,
                pinned,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.set_snapshot_pinned(&root, snapshot_id, pinned)?;
                    let project_root = eng
                        .project_by_id(&snapshot.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((snapshot, project_root))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotUpdated {
                    root_path: project_root,
                    snapshot: snapshot.clone(),
                });
                Ok(DaemonResponse::ok(snapshot))
            }

            DaemonRequest::SetSnapshotLabel {
                root_path,
                snapshot_id,
                label,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.set_snapshot_label(&root, snapshot_id, label.as_deref())?;
                    let project_root = eng
                        .project_by_id(&snapshot.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((snapshot, project_root))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotUpdated {
                    root_path: project_root,
                    snapshot: snapshot.clone(),
                });
                Ok(DaemonResponse::ok(snapshot))
            }

            DaemonRequest::TrashSnapshot {
                root_path,
                snapshot_id,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.trash_snapshot(&root, snapshot_id)?;
                    let project_root = eng
                        .project_by_id(&snapshot.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((snapshot, project_root))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotRemoved {
                    root_path: project_root,
                    snapshot_id,
                    permanent: false,
                });
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(snapshot))
            }

            DaemonRequest::ListTrashedSnapshots { root_path, limit } => {
                let engine = Arc::clone(&self.engine);
                let snapshots: Vec<Snapshot> = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.list_trashed_snapshots(&root_path, limit)
                })
                .await?;
                Ok(DaemonResponse::ok(snapshots))
            }

            DaemonRequest::RestoreTrashedSnapshot {
                root_path,
                snapshot_id,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (snapshot, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let snapshot = eng.restore_trashed_snapshot(&root, snapshot_id)?;
                    let project_root = eng
                        .project_by_id(&snapshot.project_id)?
                        .map(|p| p.root_path)
                        .unwrap_or_default();
                    Ok::<_, CoreError>((snapshot, project_root))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotCreated {
                    root_path: project_root,
                    snapshot: snapshot.clone(),
                });
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(snapshot))
            }

            DaemonRequest::PurgeSnapshot {
                root_path,
                snapshot_id,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (result, project_root) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let result = eng.purge_snapshot(&root, snapshot_id)?;
                    let project = eng.resolve_project(Path::new(&root))?;
                    Ok::<_, CoreError>((result, project.root_path))
                })
                .await?;
                self.publish(DaemonEvent::SnapshotRemoved {
                    root_path: project_root,
                    snapshot_id,
                    permanent: true,
                });
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(result))
            }

            DaemonRequest::GetSnapshotDiff {
                root_path,
                snapshot_id,
            } => {
                let engine = Arc::clone(&self.engine);
                let diff = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.get_snapshot_diff(&root_path, snapshot_id)
                })
                .await?;
                Ok(DaemonResponse::ok(diff))
            }

            DaemonRequest::ListRuns { root_path, limit } => {
                let engine = Arc::clone(&self.engine);
                let runs: Vec<RunInfo> = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.list_runs(&root_path, limit)
                })
                .await?;
                Ok(DaemonResponse::ok(runs))
            }

            DaemonRequest::Restore {
                root_path,
                target_snapshot_id,
                scope,
                force_overwrite_conflicts,
                ignore_active_edits,
                filter_rel_paths,
                switch_branch,
                ignore_branch_mismatch,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let project = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.resolve_project(&root)
                })
                .await?;

                let state = self.get_state(&project.id);
                if !ignore_active_edits {
                    if let Some(st) = &state {
                        let last = st.last_activity.load(Ordering::SeqCst);
                        let now = now_ms();
                        let window = self.config_snapshot().active_edit_window_ms;
                        if last > 0 && now.saturating_sub(last) < window {
                            return Ok(DaemonResponse::ActiveEditWarning {
                                last_activity_ms: now.saturating_sub(last).max(0) as u64,
                            });
                        }
                    }
                }

                let pause_ms = self.config_snapshot().restore_pause_ms;
                let paused_flag = state.as_ref().map(|s| Arc::clone(&s.paused));
                if let Some(paused) = &paused_flag {
                    paused.store(true, Ordering::SeqCst);
                }

                let engine = Arc::clone(&self.engine);
                let root = PathBuf::from(&project.root_path);
                let paused_for_task = paused_flag.clone();
                let outcome = run_blocking(move || {
                    // Anti feedback-loop: keep the watcher paused during the
                    // restore and for a short settling window afterwards.
                    struct PauseGuard(Option<Arc<AtomicBool>>);
                    impl Drop for PauseGuard {
                        fn drop(&mut self) {
                            if let Some(paused) = &self.0 {
                                paused.store(false, Ordering::SeqCst);
                            }
                        }
                    }
                    let _guard = PauseGuard(paused_for_task);

                    let result = {
                        let mut eng = lock_engine(&engine);
                        eng.restore_with_options(
                            &root,
                            target_snapshot_id,
                            &scope,
                            force_overwrite_conflicts,
                            filter_rel_paths.as_deref(),
                            switch_branch,
                            ignore_branch_mismatch,
                        )
                    };
                    std::thread::sleep(Duration::from_millis(pause_ms));
                    result
                })
                .await;
                if let Some(paused) = &paused_flag {
                    paused.store(false, Ordering::SeqCst);
                }

                match outcome? {
                    RestoreOutcome::Conflicts(conflicts) => {
                        Ok(DaemonResponse::Conflict { conflicts })
                    }
                    RestoreOutcome::BranchMismatch(info) => Ok(DaemonResponse::BranchMismatch {
                        current_branch: info.current_branch,
                        snapshot_branch: info.snapshot_branch,
                        can_switch: info.can_switch,
                        message: info.message,
                    }),
                    RestoreOutcome::Restored(result) => {
                        if switch_branch {
                            let root = PathBuf::from(&project.root_path);
                            let root_for_task = root.clone();
                            if let Ok(status) = run_blocking(move || {
                                Ok::<_, CoreError>(git::status(&root_for_task))
                            })
                            .await
                            {
                                self.sync_branch_seen(&project.id, &status);
                                self.publish(DaemonEvent::BranchStatusChanged {
                                    root_path: project.root_path.clone(),
                                    status,
                                });
                            }
                        }
                        self.publish(DaemonEvent::RestoreCompleted {
                            root_path: project.root_path.clone(),
                            result: result.clone(),
                        });
                        self.publish_projects_changed().await;
                        Ok(DaemonResponse::ok(result))
                    }
                }
            }

            DaemonRequest::Gc => {
                let engine = Arc::clone(&self.engine);
                let stats = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.gc()
                })
                .await?;
                self.publish_projects_changed().await;
                Ok(DaemonResponse::ok(stats))
            }

            DaemonRequest::ListBranches { root_path } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let status = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.list_branches(&root)
                })
                .await?;
                if let Ok(project) = {
                    let engine = Arc::clone(&self.engine);
                    let root = root_path.clone();
                    run_blocking(move || {
                        let eng = lock_engine(&engine);
                        eng.resolve_project(&root)
                    })
                    .await
                } {
                    self.sync_branch_seen(&project.id, &status);
                }
                Ok(DaemonResponse::ok(status))
            }

            DaemonRequest::CreateBranch {
                root_path,
                name,
                switch,
            } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (project_id, project_root, status, events) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let (status, events) = eng.create_branch(&root, &name, switch)?;
                    let project = eng
                        .ensure_project(Path::new(&root))?
                        .root_path;
                    let project_id = eng
                        .resolve_project(Path::new(&project))?
                        .id;
                    Ok::<_, CoreError>((project_id, project, status, events))
                })
                .await?;
                self.sync_branch_seen(&project_id, &status);
                self.publish_branch_updates(&project_root, status.clone(), events);
                Ok(DaemonResponse::ok(status))
            }

            DaemonRequest::SwitchBranch { root_path, name } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (project_id, project_root, status, events) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let (status, events) = eng.switch_branch(&root, &name)?;
                    let project_id = eng.resolve_project(Path::new(&root))?.id;
                    Ok::<_, CoreError>((project_id, root.to_string_lossy().into_owned(), status, events))
                })
                .await?;
                self.sync_branch_seen(&project_id, &status);
                self.publish_branch_updates(&project_root, status.clone(), events);
                Ok(DaemonResponse::ok(status))
            }

            DaemonRequest::DeleteBranch { root_path, name } => {
                let engine = Arc::clone(&self.engine);
                let root = root_path.clone();
                let (project_id, project_root, status, events) = run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    let (status, events) = eng.delete_branch(&root, &name)?;
                    let project_id = eng.resolve_project(Path::new(&root))?.id;
                    Ok::<_, CoreError>((project_id, root.to_string_lossy().into_owned(), status, events))
                })
                .await?;
                self.sync_branch_seen(&project_id, &status);
                self.publish_branch_updates(&project_root, status.clone(), events);
                Ok(DaemonResponse::ok(status))
            }

            DaemonRequest::ListBranchEvents { root_path, limit } => {
                let engine = Arc::clone(&self.engine);
                let events = run_blocking(move || {
                    let eng = lock_engine(&engine);
                    eng.list_branch_events(&root_path, limit)
                })
                .await?;
                Ok(DaemonResponse::ok(events))
            }

            DaemonRequest::SubscribeEvents { .. } => {
                // Subscriptions are handled at the connection level.
                Ok(DaemonResponse::err(
                    "SubscribeEvents harus dikirim sebagai request pertama pada koneksi",
                ))
            }
        }
    }
}

/// Handle one IPC connection: read NDJSON requests, write NDJSON responses.
async fn handle_connection(
    conn: IpcStream,
    daemon: Arc<Daemon>,
    shutdown: Arc<Notify>,
) -> std::io::Result<()> {
    let (read_half, mut writer) = tokio::io::split(conn);
    let mut reader = BufReader::new(read_half);

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: DaemonRequest = match serde_json::from_str(trimmed) {
            Ok(request) => request,
            Err(err) => {
                write_json_line(&mut writer, &DaemonResponse::err(format!("request JSON tidak valid: {err}"))).await?;
                continue;
            }
        };

        match request {
            DaemonRequest::SubscribeEvents { root_path } => {
                let filter = root_path.as_ref().map(|p| root_key(p));
                let mut receiver = daemon.subscribe();
                write_json_line(
                    &mut writer,
                    &DaemonResponse::ok(serde_json::json!({ "subscribed": true })),
                )
                .await?;
                loop {
                    match receiver.recv().await {
                        Ok(event) => {
                            if let Some(filter) = &filter {
                                let matches = match event.root_path() {
                                    Some(event_root) => event_root == filter,
                                    None => matches!(event, DaemonEvent::ProjectsChanged { .. }),
                                };
                                if !matches {
                                    continue;
                                }
                            }
                            write_json_line(&mut writer, &event).await?;
                        }
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::debug!(skipped, "subscriber event tertinggal");
                            continue;
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                break;
            }
            DaemonRequest::Shutdown => {
                let response = daemon.handle_request(DaemonRequest::Shutdown).await;
                let _ = write_json_line(&mut writer, &response).await;
                shutdown.notify_one();
                break;
            }
            other => {
                let response = daemon.handle_request(other).await;
                write_json_line(&mut writer, &response).await?;
            }
        }
    }
    Ok(())
}

async fn write_json_line<W: AsyncWriteExt + Unpin, T: serde::Serialize>(
    writer: &mut W,
    value: &T,
) -> std::io::Result<()> {
    let mut line = serde_json::to_string(value)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Run the daemon until Ctrl+C. Returns Ok(()) if another daemon already holds
/// the lock (single-instance guarantee).
pub async fn run_daemon(
    data_dir: Option<PathBuf>,
    config: Option<snapback_core::EngineConfig>,
) -> anyhow::Result<()> {
    let data_dir = data_dir.unwrap_or_else(snapback_core::resolve_data_dir);
    std::fs::create_dir_all(data_dir.join("run"))?;

    let _lock_file = match acquire_daemon_lock(&data_dir)? {
        LockOutcome::Acquired(file) => file,
        LockOutcome::AlreadyRunning => {
            tracing::info!("snapbackd lain sudah berjalan; proses ini berhenti");
            return Ok(());
        }
    };

    let engine = match config {
        Some(cfg) => Engine::open_with_config(&data_dir, cfg)?,
        None => Engine::open(&data_dir)?,
    };
    let config_snapshot = engine.config().clone();

    let (events_tx, _) = broadcast::channel::<DaemonEvent>(EVENT_CHANNEL_CAPACITY);
    let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<InternalMsg>();
    let daemon = Arc::new(Daemon::new(
        engine,
        data_dir.clone(),
        events_tx,
        internal_tx,
    ));

    // Internal watcher event pump.
    {
        let daemon = Arc::clone(&daemon);
        tokio::spawn(async move {
            while let Some(message) = internal_rx.recv().await {
                daemon.handle_internal(message).await;
            }
        });
    }

    // Start watching every known active project immediately so a hidden or
    // autostart launch records changes without the UI opening first.
    {
        let daemon = Arc::clone(&daemon);
        tokio::spawn(async move {
            daemon.auto_watch_projects().await;
        });
    }

    // Lightweight branch monitor: detects branch-only actions performed by
    // agents outside Snapback through the real `git` CLI.
    {
        let daemon = Arc::clone(&daemon);
        let period = Duration::from_millis(800);
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        tokio::spawn(async move {
            loop {
                ticker.tick().await;
                daemon.poll_branches().await;
            }
        });
    }

    // Periodic auto-GC.
    if config_snapshot.auto_gc {
        let daemon = Arc::clone(&daemon);
        let interval_secs = config_snapshot.gc_interval_secs.max(30);
        tokio::spawn(async move {
            let period = Duration::from_secs(interval_secs);
            let mut ticker =
                tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            loop {
                ticker.tick().await;
                let engine = Arc::clone(&daemon.engine);
                match run_blocking(move || {
                    let mut eng = lock_engine(&engine);
                    eng.gc()
                })
                .await
                {
                    Ok(stats) => tracing::debug!(?stats, "auto GC selesai"),
                    Err(err) => tracing::warn!(%err, "auto GC gagal"),
                }
            }
        });
    }

    // Remove a stale socket file left by a previous crash (we hold the lock,
    // so no live daemon can own it).
    cleanup_stale_socket();

    let name = socket_name()?;
    let listener = ListenerOptions::new().name(name).create_tokio()?;
    let shutdown = Arc::new(Notify::new());
    tracing::info!(
        endpoint = %crate::paths::ipc_endpoint(),
        data_dir = %data_dir.display(),
        "snapbackd siap mendengarkan IPC lokal"
    );

    loop {
        tokio::select! {
            _ = shutdown_signal() => {
                tracing::info!("snapbackd berhenti");
                break;
            }
            _ = shutdown.notified() => {
                tracing::info!("snapbackd berhenti lewat IPC");
                break;
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok(conn) => {
                        let daemon = Arc::clone(&daemon);
                        let shutdown = Arc::clone(&shutdown);
                        tokio::spawn(async move {
                            if let Err(err) = handle_connection(conn, daemon, shutdown).await {
                                tracing::debug!(%err, "koneksi IPC berakhir");
                            }
                        });
                    }
                    Err(err) => {
                        tracing::warn!(%err, "gagal menerima koneksi IPC");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        }
    }

    drop(listener);
    cleanup_stale_socket();
    Ok(())
}
