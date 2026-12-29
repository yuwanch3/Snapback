//! Tauri v2 shell for the Snapback desktop app.
//!
//! The webview never talks to the daemon directly: every command below
//! forwards to `snapbackd` over the local NDJSON IPC endpoint (auto-starting
//! the daemon when needed) and returns plain JSON to the frontend. Real-time
//! daemon events are relayed to the UI on the `snapback://event` channel.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use snapback_daemon::{ensure_daemon_running, request_auto, request_once};
use snapback_protocol::{
    BranchEvent, ConflictFile, DaemonEvent, DaemonRequest, DaemonResponse, GcStats, GitStatus,
    ProjectInfo, RestoreResult, RestoreScope, RunInfo, Snapshot, SnapshotDiff,
    SnapshotPurgeResult,
};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};

/// Owner's Saweria page. Hardcoded on purpose: the webview never supplies a URL.
const SUPPORT_URL: &str = "https://saweria.co/yuwanche";

/// Clients supported by `snapback mcp-config`; kept in sync with the CLI.
const MCP_CLIENTS: [(&str, &str); 19] = [
    ("claude-desktop", "Claude Desktop"),
    ("claude-code", "Claude Code"),
    ("opencode", "OpenCode"),
    ("cursor", "Cursor"),
    ("windsurf", "Windsurf"),
    ("codex", "Codex / ChatGPT Desktop"),
    ("hermes", "Hermes Agent"),
    ("openclaw", "OpenClaw"),
    ("gemini-cli", "Gemini CLI"),
    ("antigravity", "Google Antigravity (Desktop / CLI)"),
    ("qwen-code", "Qwen Code"),
    ("vscode-copilot", "VS Code / GitHub Copilot"),
    ("cline", "Cline"),
    ("kilo-code", "Kilo Code"),
    ("zed", "Zed"),
    ("lm-studio", "LM Studio"),
    ("kiro", "Kiro"),
    ("factory-droid", "Factory Droid"),
    ("goose", "Goose"),
];

struct BridgeState {
    stop_events: Arc<AtomicBool>,
}

// ---------------------------------------------------------------------------
// Daemon bridge helpers
// ---------------------------------------------------------------------------

/// Run a blocking closure on Tauri's blocking pool so IPC never stalls the
/// webview's main thread.
async fn blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|err| format!("tugas latar gagal: {err}"))?
}

fn daemon_data<T: DeserializeOwned>(request: DaemonRequest) -> Result<T, String> {
    match request_auto(&request) {
        Ok(DaemonResponse::Ok { data }) => {
            serde_json::from_value(data).map_err(|err| format!("respons daemon tidak terduga: {err}"))
        }
        Ok(DaemonResponse::Err { message }) => Err(message),
        Ok(DaemonResponse::Conflict { conflicts }) => {
            Err(format!("daemon melaporkan {} konflik", conflicts.len()))
        }
        Ok(DaemonResponse::ActiveEditWarning { .. }) => {
            Err("daemon meminta konfirmasi edit aktif".to_string())
        }
        Ok(DaemonResponse::BranchMismatch { message, .. }) => Err(message),
        Err(err) => Err(err.to_string()),
    }
}

#[derive(Debug, Serialize)]
struct BootstrapInfo {
    version: String,
    data_dir: String,
    projects: Vec<ProjectInfo>,
    autostart_enabled: bool,
}

/// Mirror of the frontend's `RestoreReply` discriminated union.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum RestoreReply {
    Ok { result: RestoreResult },
    Conflict { conflicts: Vec<ConflictFile> },
    ActiveEditWarning { last_activity_ms: u64 },
    BranchMismatch {
        current_branch: Option<String>,
        snapshot_branch: String,
        can_switch: bool,
        message: String,
    },
}

#[tauri::command]
async fn bootstrap(app: AppHandle) -> Result<BootstrapInfo, String> {
    use tauri_plugin_autostart::ManagerExt;
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let version = app.package_info().version.to_string();
    blocking(move || {
        let projects: Vec<ProjectInfo> = daemon_data(DaemonRequest::ListProjects {
            include_deleted: false,
        })?;
        let data_dir = snapback_core::resolve_data_dir().to_string_lossy().into_owned();
        Ok(BootstrapInfo {
            version,
            data_dir,
            projects,
            autostart_enabled,
        })
    })
    .await
}

#[tauri::command]
async fn list_projects(include_deleted: Option<bool>) -> Result<Vec<ProjectInfo>, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListProjects {
            include_deleted: include_deleted.unwrap_or(false),
        })
    })
    .await
}

/// Remove a project from Snapback (soft trash or permanent history purge).
/// Never touches the user's project folder.
#[tauri::command]
async fn remove_project(root_path: String, permanent: Option<bool>) -> Result<Value, String> {
    blocking(move || {
        let removed: Value = daemon_data(DaemonRequest::RemoveProject {
            root_path: PathBuf::from(root_path),
            permanent: permanent.unwrap_or(false),
        })?;
        Ok(removed)
    })
    .await
}

#[tauri::command]
async fn restore_project(root_path: String) -> Result<ProjectInfo, String> {
    blocking(move || {
        daemon_data(DaemonRequest::RestoreProject {
            root_path: PathBuf::from(root_path),
        })
    })
    .await
}

#[tauri::command]
async fn ensure_project(root_path: String) -> Result<ProjectInfo, String> {
    blocking(move || {
        daemon_data(DaemonRequest::EnsureProject {
            root_path: PathBuf::from(root_path),
        })
    })
    .await
}

#[tauri::command]
async fn watch_project(root_path: String) -> Result<ProjectInfo, String> {
    blocking(move || {
        daemon_data(DaemonRequest::WatchProject {
            root_path: PathBuf::from(root_path),
        })
    })
    .await
}

/// Re-establish the watcher, capture missed changes and refresh branch state.
#[tauri::command]
async fn refresh_watch(root_path: String) -> Result<ProjectInfo, String> {
    blocking(move || {
        daemon_data(DaemonRequest::RefreshWatch {
            root_path: PathBuf::from(root_path),
        })
    })
    .await
}

/// Opt in/out of watching hidden files/folders (default off).
#[tauri::command]
async fn set_watch_hidden(root_path: String, enabled: bool) -> Result<ProjectInfo, String> {
    blocking(move || {
        daemon_data(DaemonRequest::SetWatchHidden {
            root_path: PathBuf::from(root_path),
            enabled,
        })
    })
    .await
}

/// Unregister the watcher from the daemon; the project stays registered so its
/// history remains reachable and it can be re-watched later.
#[tauri::command]
async fn unwatch_project(root_path: String) -> Result<Option<ProjectInfo>, String> {
    blocking(move || {
        let root = PathBuf::from(root_path);
        let _: Value = daemon_data(DaemonRequest::UnwatchProject {
            root_path: root.clone(),
        })?;
        let info: ProjectInfo = daemon_data(DaemonRequest::EnsureProject { root_path: root })?;
        Ok(Some(info))
    })
    .await
}

#[tauri::command]
async fn list_snapshots(root_path: String, limit: Option<usize>) -> Result<Vec<Snapshot>, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListSnapshots {
            root_path: PathBuf::from(root_path),
            limit: limit.unwrap_or(60),
        })
    })
    .await
}

#[tauri::command]
async fn list_runs(root_path: String, limit: Option<usize>) -> Result<Vec<RunInfo>, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListRuns {
            root_path: PathBuf::from(root_path),
            limit: limit.unwrap_or(40),
        })
    })
    .await
}

#[tauri::command]
async fn snapshot_diff(root_path: String, snapshot_id: i64) -> Result<SnapshotDiff, String> {
    blocking(move || {
        daemon_data(DaemonRequest::GetSnapshotDiff {
            root_path: PathBuf::from(root_path),
            snapshot_id,
        })
    })
    .await
}

#[tauri::command]
async fn set_snapshot_pinned(
    root_path: String,
    snapshot_id: i64,
    pinned: bool,
) -> Result<Snapshot, String> {
    blocking(move || {
        daemon_data(DaemonRequest::SetSnapshotPinned {
            root_path: PathBuf::from(root_path),
            snapshot_id,
            pinned,
        })
    })
    .await
}

#[tauri::command]
async fn set_snapshot_label(
    root_path: String,
    snapshot_id: i64,
    label: Option<String>,
) -> Result<Snapshot, String> {
    blocking(move || {
        daemon_data(DaemonRequest::SetSnapshotLabel {
            root_path: PathBuf::from(root_path),
            snapshot_id,
            label: label
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty()),
        })
    })
    .await
}

#[tauri::command]
async fn trash_snapshot(root_path: String, snapshot_id: i64) -> Result<Snapshot, String> {
    blocking(move || {
        daemon_data(DaemonRequest::TrashSnapshot {
            root_path: PathBuf::from(root_path),
            snapshot_id,
        })
    })
    .await
}

#[tauri::command]
async fn list_trashed_snapshots(
    root_path: String,
    limit: Option<usize>,
) -> Result<Vec<Snapshot>, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListTrashedSnapshots {
            root_path: PathBuf::from(root_path),
            limit: limit.unwrap_or(100),
        })
    })
    .await
}

#[tauri::command]
async fn restore_trashed_snapshot(root_path: String, snapshot_id: i64) -> Result<Snapshot, String> {
    blocking(move || {
        daemon_data(DaemonRequest::RestoreTrashedSnapshot {
            root_path: PathBuf::from(root_path),
            snapshot_id,
        })
    })
    .await
}

#[tauri::command]
async fn purge_snapshot(
    root_path: String,
    snapshot_id: i64,
) -> Result<SnapshotPurgeResult, String> {
    blocking(move || {
        daemon_data(DaemonRequest::PurgeSnapshot {
            root_path: PathBuf::from(root_path),
            snapshot_id,
        })
    })
    .await
}

#[tauri::command]
async fn list_branches(root_path: String) -> Result<GitStatus, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListBranches {
            root_path: PathBuf::from(root_path),
        })
    })
    .await
}

#[tauri::command]
async fn create_branch(root_path: String, name: String, switch: Option<bool>) -> Result<GitStatus, String> {
    blocking(move || {
        daemon_data(DaemonRequest::CreateBranch {
            root_path: PathBuf::from(root_path),
            name,
            switch: switch.unwrap_or(true),
        })
    })
    .await
}

#[tauri::command]
async fn switch_branch(root_path: String, name: String) -> Result<GitStatus, String> {
    blocking(move || {
        daemon_data(DaemonRequest::SwitchBranch {
            root_path: PathBuf::from(root_path),
            name,
        })
    })
    .await
}

#[tauri::command]
async fn delete_branch(root_path: String, name: String) -> Result<GitStatus, String> {
    blocking(move || {
        daemon_data(DaemonRequest::DeleteBranch {
            root_path: PathBuf::from(root_path),
            name,
        })
    })
    .await
}

#[tauri::command]
async fn list_branch_events(
    root_path: String,
    limit: Option<usize>,
) -> Result<Vec<BranchEvent>, String> {
    blocking(move || {
        daemon_data(DaemonRequest::ListBranchEvents {
            root_path: PathBuf::from(root_path),
            limit: limit.unwrap_or(100),
        })
    })
    .await
}

#[tauri::command]
async fn create_checkpoint(root_path: String, label: Option<String>) -> Result<Snapshot, String> {
    blocking(move || {
        daemon_data(DaemonRequest::CreateCheckpoint {
            root_path: PathBuf::from(root_path),
            source: "manual".to_string(),
            label: label
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty()),
            run_id: None,
        })
    })
    .await
}

#[tauri::command]
async fn restore(
    root_path: String,
    target_snapshot_id: i64,
    scope: RestoreScope,
    force: bool,
    ignore_active: bool,
    filter_rel_paths: Option<Vec<String>>,
    switch_branch: Option<bool>,
    ignore_branch_mismatch: Option<bool>,
) -> Result<RestoreReply, String> {
    blocking(move || {
        let request = DaemonRequest::Restore {
            root_path: PathBuf::from(root_path),
            target_snapshot_id,
            scope,
            force_overwrite_conflicts: force,
            ignore_active_edits: ignore_active,
            filter_rel_paths: filter_rel_paths
                .map(|paths| paths.into_iter().map(PathBuf::from).collect()),
            switch_branch: switch_branch.unwrap_or(false),
            ignore_branch_mismatch: ignore_branch_mismatch.unwrap_or(false),
        };
        match request_auto(&request) {
            Ok(DaemonResponse::Ok { data }) => {
                let result: RestoreResult = serde_json::from_value(data)
                    .map_err(|err| format!("gagal membaca hasil restore: {err}"))?;
                Ok(RestoreReply::Ok { result })
            }
            Ok(DaemonResponse::Conflict { conflicts }) => Ok(RestoreReply::Conflict { conflicts }),
            Ok(DaemonResponse::ActiveEditWarning { last_activity_ms }) => {
                Ok(RestoreReply::ActiveEditWarning { last_activity_ms })
            }
            Ok(DaemonResponse::BranchMismatch {
                current_branch,
                snapshot_branch,
                can_switch,
                message,
            }) => Ok(RestoreReply::BranchMismatch {
                current_branch,
                snapshot_branch,
                can_switch,
                message,
            }),
            Ok(DaemonResponse::Err { message }) => Err(message),
            Err(err) => Err(err.to_string()),
        }
    })
    .await
}

#[tauri::command]
async fn gc() -> Result<GcStats, String> {
    blocking(|| daemon_data(DaemonRequest::Gc)).await
}

// ---------------------------------------------------------------------------
// Sidecar: `snapback` CLI used for the MCP config helper
// ---------------------------------------------------------------------------

fn exe_name(stem: &str) -> String {
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

fn target_sidecar_name() -> String {
    format!(
        "snapback-{}{}",
        env!("SNAPBACK_TARGET_TRIPLE"),
        std::env::consts::EXE_SUFFIX
    )
}

/// Locate the `snapback` CLI sidecar:
/// 1. `SNAPBACK_BIN` override,
/// 2. bundled sidecar next to the desktop executable,
/// 3. dev-time copy under `src-tauri/binaries/`.
fn sidecar_path() -> Result<PathBuf, String> {
    if let Ok(raw) = std::env::var("SNAPBACK_BIN") {
        let raw = raw.trim();
        if !raw.is_empty() {
            let path = PathBuf::from(raw);
            if path.is_file() {
                return Ok(path);
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(exe_name("snapback")));
            candidates.push(dir.join(target_sidecar_name()));
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dev_binaries = manifest_dir.join("binaries");
    candidates.push(dev_binaries.join(target_sidecar_name()));
    candidates.push(dev_binaries.join(exe_name("snapback")));

    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }

    let searched = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "binary sidecar `snapback` tidak ditemukan. Dicari di: {searched}. Jalankan `cargo build -p snapback-cli` lalu salin ke src-tauri/binaries/."
    ))
}

fn run_sidecar(args: &[&str]) -> Result<(bool, String, String), String> {
    let bin = sidecar_path()?;
    let mut command = Command::new(&bin);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: never flash a console for the helper.
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|err| format!("gagal menjalankan {}: {err}", bin.display()))?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

fn mcp_label(client: &str) -> &'static str {
    MCP_CLIENTS
        .iter()
        .find(|(id, _)| *id == client)
        .map(|(_, label)| *label)
        .unwrap_or("AI Client")
}

fn mcp_error_entry(client: &str, message: &str) -> Value {
    json!({
        "client": client,
        "label": mcp_label(client),
        "config_path": "",
        "file_exists": false,
        "status": "gagal",
        "installed": false,
        "changed": false,
        "snippet": message,
        "backup_path": null,
    })
}

fn mcp_plan_impl() -> Result<Vec<Value>, String> {
    let mut entries = Vec::with_capacity(MCP_CLIENTS.len());
    for (client, _) in MCP_CLIENTS {
        let (ok, stdout, stderr) = run_sidecar(&["mcp-config", "--client", client, "--json"])?;
        let mut pushed = false;
        if ok {
            if let Ok(Value::Array(mut list)) = serde_json::from_str::<Value>(&stdout) {
                if !list.is_empty() {
                    entries.push(list.remove(0));
                    pushed = true;
                }
            }
        }
        if !pushed {
            let raw = if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            };
            let message = if raw.is_empty() {
                "tidak ada output dari `snapback mcp-config`"
            } else {
                raw
            };
            entries.push(mcp_error_entry(client, message));
        }
    }
    Ok(entries)
}

fn mcp_install_impl(client: &str) -> Result<Vec<Value>, String> {
    if !MCP_CLIENTS.iter().any(|(id, _)| *id == client) {
        return Err(format!("client MCP tidak dikenal: '{client}'"));
    }
    let (ok, stdout, stderr) = run_sidecar(&["mcp-config", "--client", client, "--install", "--json"])?;
    if !ok {
        let raw = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(if raw.is_empty() {
            "`snapback mcp-config --install` gagal".to_string()
        } else {
            raw.to_string()
        });
    }
    match serde_json::from_str::<Value>(&stdout) {
        Ok(Value::Array(list)) => Ok(list),
        Ok(other) => Ok(vec![other]),
        Err(err) => Err(format!("output mcp-config bukan JSON yang valid: {err}")),
    }
}

#[tauri::command]
async fn mcp_plan() -> Result<Vec<Value>, String> {
    blocking(mcp_plan_impl).await
}

#[tauri::command]
async fn mcp_install(client: String) -> Result<Vec<Value>, String> {
    blocking(move || mcp_install_impl(&client)).await
}

// ---------------------------------------------------------------------------
// App-level commands: autostart, tray, data folder
// ---------------------------------------------------------------------------

#[tauri::command]
async fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let outcome = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    outcome.map_err(|err| format!("gagal mengubah pengaturan autostart: {err}"))?;
    Ok(manager.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
async fn hide_to_tray(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn hidden_start_requested() -> bool {
    std::env::args().any(|arg| arg == "--hidden" || arg == "--minimized")
}

/// Enable launch-at-login once on first run (default enabled after install).
/// A marker in the data dir records the one-time default so an explicit user
/// choice to disable autostart in Settings is never overridden on next launch.
fn ensure_default_autostart(app: &tauri::App) {
    use tauri_plugin_autostart::ManagerExt;
    let data_dir = snapback_core::resolve_data_dir();
    let marker = data_dir.join("autostart-default-v1");
    if marker.exists() {
        return;
    }
    let manager = app.autolaunch();
    if !manager.is_enabled().unwrap_or(false) {
        if let Err(err) = manager.enable() {
            eprintln!("[snapback] gagal mengaktifkan autostart bawaan: {err}");
            return;
        }
    }
    if let Err(err) = std::fs::create_dir_all(&data_dir) {
        eprintln!("[snapback] gagal menyiapkan folder data untuk penanda autostart: {err}");
        return;
    }
    if let Err(err) = std::fs::write(&marker, b"enabled\n") {
        eprintln!("[snapback] gagal menulis penanda autostart: {err}");
    }
}

/// Warm up `snapbackd` off the UI thread so a hidden/tray launch (for example
/// at login) is already watching and recording before any window is shown.
fn start_background_daemon_bootstrap() {
    let spawned = std::thread::Builder::new()
        .name("snapback-daemon-bootstrap".to_string())
        .spawn(|| {
            if let Err(err) = ensure_daemon_running() {
                eprintln!("[snapback] gagal memulai daemon latar: {err}");
            }
        });
    if let Err(err) = spawned {
        eprintln!("[snapback] gagal membuat thread bootstrap daemon: {err}");
    }
}

#[tauri::command]
async fn open_data_dir() -> Result<(), String> {
    blocking(|| {
        let dir = snapback_core::resolve_data_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|err| format!("gagal menyiapkan folder data {}: {err}", dir.display()))?;
        open_in_file_manager(&dir)
    })
    .await
}

fn open_in_file_manager(dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let spawned = Command::new("explorer").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let spawned = Command::new("open").arg(dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let spawned = Command::new("xdg-open").arg(dir).spawn();
    spawned
        .map(|_| ())
        .map_err(|err| format!("gagal membuka folder data: {err}"))
}

#[tauri::command]
async fn open_support_page() -> Result<(), String> {
    blocking(|| open_in_browser(SUPPORT_URL)).await
}

fn open_in_browser(url: &str) -> Result<(), String> {
    let mut command;
    #[cfg(target_os = "windows")]
    {
        command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
    }
    #[cfg(target_os = "macos")]
    {
        command = Command::new("open");
        command.arg(url);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        command = Command::new("xdg-open");
        command.arg(url);
    }
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("{url} ({err})"))?;
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Tray + window behaviour
// ---------------------------------------------------------------------------

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Tampilkan Snapback", true, None::<&str>)?;
    let hide_item = MenuItem::with_id(app, "hide", "Sembunyikan ke Tray", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &hide_item,
            &PredefinedMenuItem::separator(app)?,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("snapback-tray")
        .tooltip("Snapback — mesin waktu lokal")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "hide" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

fn attach_window_handlers(app: &tauri::App) {
    if let Some(window) = app.get_webview_window("main") {
        let handle = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Closing the window keeps Snapback running in the tray.
                api.prevent_close();
                let _ = handle.hide();
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Real-time daemon event bridge
// ---------------------------------------------------------------------------

fn sleep_interruptible(total: Duration, stop: &AtomicBool) {
    let step = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    while waited < total {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(step);
        waited += step;
    }
}

fn start_event_bridge(app: AppHandle) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);

    let spawned = std::thread::Builder::new()
        .name("snapback-events".to_string())
        .spawn(move || {
            use interprocess::local_socket::{prelude::*, Stream};

            while !stop_thread.load(Ordering::SeqCst) {
                let connected = (|| -> std::io::Result<()> {
                    let name = snapback_daemon::paths::socket_name()
                        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidInput, err))?;
                    let mut stream = Stream::connect(name)?;
                    let request = DaemonRequest::SubscribeEvents { root_path: None };
                    let mut payload = serde_json::to_string(&request)
                        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
                    payload.push('\n');
                    stream.write_all(payload.as_bytes())?;
                    stream.flush()?;

                    let reader = BufReader::new(stream);
                    for line in reader.lines() {
                        if stop_thread.load(Ordering::SeqCst) {
                            break;
                        }
                        let line = line?;
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        // The first line is the subscription ack; only forward
                        // objects that decode as real daemon events.
                        if let Ok(event) = serde_json::from_str::<DaemonEvent>(trimmed) {
                            let _ = app.emit("snapback://event", event);
                        }
                    }
                    Ok(())
                })();

                if connected.is_err() || stop_thread.load(Ordering::SeqCst) {
                    if stop_thread.load(Ordering::SeqCst) {
                        break;
                    }
                    // Keep the daemon alive (auto-start it) and retry shortly.
                    let _ = request_once(&DaemonRequest::Ping)
                        .or_else(|_| ensure_daemon_running().map(|_| DaemonResponse::ok(json!(null))));
                    sleep_interruptible(Duration::from_millis(500), &stop_thread);
                } else {
                    // Clean EOF (daemon stopped): reconnect after a short pause.
                    sleep_interruptible(Duration::from_millis(250), &stop_thread);
                }
            }
        });

    if let Err(err) = spawned {
        eprintln!("[snapback] gagal memulai thread event daemon: {err}");
    }
    stop
}

/// Make sure the daemon auto-spawn can find the sidecar in dev layout too.
fn ensure_daemon_env() {
    if std::env::var_os("SNAPBACK_BIN").is_none() {
        if let Ok(path) = sidecar_path() {
            std::env::set_var("SNAPBACK_BIN", path);
        }
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .setup(|app| {
            ensure_daemon_env();
            ensure_default_autostart(app);
            let start_hidden = hidden_start_requested();
            let stop_events = start_event_bridge(app.handle().clone());
            app.manage(BridgeState { stop_events });
            if let Err(err) = build_tray(app) {
                eprintln!("[snapback] ikon tray tidak tersedia: {err}");
            }
            attach_window_handlers(app);
            if start_hidden {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            start_background_daemon_bootstrap();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            list_projects,
            remove_project,
            restore_project,
            ensure_project,
            watch_project,
            refresh_watch,
            set_watch_hidden,
            unwatch_project,
            list_snapshots,
            list_trashed_snapshots,
            list_runs,
            snapshot_diff,
            set_snapshot_pinned,
            set_snapshot_label,
            trash_snapshot,
            restore_trashed_snapshot,
            purge_snapshot,
            create_checkpoint,
            restore,
            gc,
            list_branches,
            create_branch,
            switch_branch,
            delete_branch,
            list_branch_events,
            mcp_plan,
            mcp_install,
            set_autostart,
            hide_to_tray,
            open_data_dir,
            open_support_page,
        ])
        .build(tauri::generate_context!())
        .expect("gagal membangun aplikasi Snapback")
        .run(|app_handle, event| match event {
            RunEvent::ExitRequested { api, code, .. } => {
                // With a tray icon the app keeps living when all windows are
                // hidden; only an explicit exit (tray "Keluar") may quit.
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            RunEvent::Exit => {
                if let Some(state) = app_handle.try_state::<BridgeState>() {
                    state.stop_events.store(true, Ordering::SeqCst);
                }
            }
            _ => {}
        });
}
