//! The Snapback daemon: IPC server, per-project watcher states and request routing.

use crate::paths::{acquire_daemon_lock, cleanup_stale_socket, socket_name, LockOutcome};
use interprocess::local_socket::{
    tokio::{prelude::*, Stream as IpcStream},
    ListenerOptions,
};
use snapback_core::db::now_ms;
use snapback_core::engine::root_key;
use snapback_core::watcher::{spawn_watcher, WatchHandle};
use snapback_core::{CoreError, Engine, RestoreOutcome};
use snapback_protocol::{
    DaemonEvent, DaemonRequest, DaemonResponse, ProjectInfo, RunInfo, Snapshot, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc};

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

    async fn hydrated_projects(&self) -> Result<Vec<ProjectInfo>, CoreError> {
        let engine = Arc::clone(&self.engine);
        let mut projects = run_blocking(move || {
            let eng = lock_engine(&engine);
            eng.list_projects()
        })
        .await?;
        for project in projects.iter_mut() {
            self.apply_runtime(project);
        }
        Ok(projects)
    }

    async fn publish_projects_changed(&self) {
        match self.hydrated_projects().await {
            Ok(projects) => self.publish(DaemonEvent::ProjectsChanged { projects }),
            Err(err) => tracing::warn!(%err, "gagal memuat daftar project untuk event"),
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

            DaemonRequest::DaemonStatus => {
                let projects = self.hydrated_projects().await?;
                Ok(DaemonResponse::ok(serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "protocol": PROTOCOL_VERSION,
                    "pid": std::process::id(),
                    "data_dir": self.data_dir.to_string_lossy(),
                    "projects": projects,
                })))
            }

            DaemonRequest::ListProjects => {
                let projects = self.hydrated_projects().await?;
                Ok(DaemonResponse::ok(projects))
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

                let spawn_result: Result<(), CoreError> = {
                    let mut guard = lock_mutex(&state.watcher);
                    if guard.is_none() {
                        let config = self.config_snapshot();
                        let tx_flush = self.internal_tx.clone();
                        let tx_error = self.internal_tx.clone();
                        let pid_flush = project.id.clone();
                        let pid_error = project.id.clone();
                        match spawn_watcher(
                            canonical.clone(),
                            config,
                            Arc::clone(&state.paused),
                            Arc::clone(&state.last_activity),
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
                        ) {
                            Ok(handle) => {
                                *guard = Some(handle);
                                Ok(())
                            }
                            Err(err) => Err(err),
                        }
                    } else {
                        Ok(())
                    }
                };
                spawn_result?;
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

                let removed = self
                    .projects
                    .write()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&project.id);
                if let Some(state) = removed {
                    state.watched.store(false, Ordering::SeqCst);
                    let watcher_slot = {
                        let mut guard = lock_mutex(&state.watcher);
                        guard.take()
                    };
                    if let Some(mut handle) = watcher_slot {
                        run_blocking(move || {
                            handle.stop();
                            Ok(())
                        })
                        .await?;
                    }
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
                        eng.restore_filtered(
                            &root,
                            target_snapshot_id,
                            &scope,
                            force_overwrite_conflicts,
                            filter_rel_paths.as_deref(),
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
                    RestoreOutcome::Restored(result) => {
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
async fn handle_connection(conn: IpcStream, daemon: Arc<Daemon>) -> std::io::Result<()> {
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
            accepted = listener.accept() => {
                match accepted {
                    Ok(conn) => {
                        let daemon = Arc::clone(&daemon);
                        tokio::spawn(async move {
                            if let Err(err) = handle_connection(conn, daemon).await {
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
