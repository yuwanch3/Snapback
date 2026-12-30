//! Daemon calls used by the interactive menu. Everything goes through the
//! existing `DaemonRequest` protocol; nothing here blocks the UI thread.

use super::i18n::Lang;
use crate::mcp_config::{self, Client, McpEnv};
use snapback_daemon::request_auto;
use snapback_protocol::{
    BranchEvent, ConflictFile, DaemonRequest, DaemonResponse, GcStats, GitStatus, ProjectInfo,
    RestoreResult, RestoreScope, RunInfo, Snapshot, SnapshotDiff, SnapshotPurgeResult,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Fixed support page. Deliberately hardcoded: never read from config, args,
/// or any interactive input.
pub const SUPPORT_URL: &str = "https://saweria.co/yuwanche";

/// Try to open the support page in the default browser. Best effort only:
/// failures are ignored because the support screen always shows the address.
pub fn open_support_page() {
    let mut command;
    #[cfg(target_os = "windows")]
    {
        command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", SUPPORT_URL]);
    }
    #[cfg(target_os = "macos")]
    {
        command = Command::new("open");
        command.arg(SUPPORT_URL);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        command = Command::new("xdg-open");
        command.arg(SUPPORT_URL);
    }
    if let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

pub fn request(req: &DaemonRequest) -> Result<DaemonResponse, String> {
    request_auto(req).map_err(|err| format!("gagal menghubungi snapbackd: {err}"))
}

pub fn call_raw(req: &DaemonRequest) -> Result<DaemonResponse, String> {
    request(req)
}

pub fn call_ok<T: serde::de::DeserializeOwned>(req: DaemonRequest) -> Result<T, String> {
    match request(&req)? {
        DaemonResponse::Ok { data } => {
            serde_json::from_value(data).map_err(|err| format!("gagal membaca respons daemon: {err}"))
        }
        DaemonResponse::Err { message } => Err(message),
        DaemonResponse::Conflict { .. } => Err("konflik terdeteksi".to_string()),
        DaemonResponse::ActiveEditWarning { .. } => {
            Err("agent sepertinya masih menulis".to_string())
        }
        DaemonResponse::BranchMismatch { message, .. } => Err(message),
    }
}

pub fn canonical_or_self(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(canon) => PathBuf::from(strip_verbatim(&canon.to_string_lossy())),
        Err(_) => path.to_path_buf(),
    }
}

/// Compare two paths after normalizing what we can (case-insensitive on
/// Windows, canonicalized when the folder exists).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let ca = canonical_or_self(a);
    let cb = canonical_or_self(b);
    if ca == cb {
        return true;
    }
    let sa = strip_verbatim(&ca.to_string_lossy()).replace('\\', "/");
    let sb = strip_verbatim(&cb.to_string_lossy()).replace('\\', "/");
    if cfg!(windows) {
        sa.trim_end_matches('/').eq_ignore_ascii_case(sb.trim_end_matches('/'))
    } else {
        sa.trim_end_matches('/') == sb.trim_end_matches('/')
    }
}

fn strip_verbatim(path: &str) -> String {
    let mut s = path.to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    s
}

/// Shorten the user's home directory to `~` for display.
pub fn display_path(lang: Lang, path: &Path) -> String {
    let raw = strip_verbatim(&path.to_string_lossy());
    let home = std::env::var("HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.trim().is_empty()));
    if let Some(home) = home {
        let home = strip_verbatim(&home).trim_end_matches(['\\', '/']).to_string();
        if raw.len() > home.len()
            && raw[..home.len()].eq_ignore_ascii_case(&home)
            && matches!(raw.as_bytes()[home.len()], b'\\' | b'/')
        {
            let rest = &raw[home.len() + 1..];
            return format!("~{}{}", if cfg!(windows) { "\\" } else { "/" }, rest);
        }
    }
    let _ = lang;
    raw
}

/// Quote one argument for copy-paste into a shell (double quotes, no shell is
/// ever invoked by the menu itself).
pub fn quote_arg(value: &str) -> String {
    let safe = !value.is_empty()
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\' | ':' | '@' | '+' | '=' | ',')
        });
    if safe {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('"', "\\\""))
    }
}

/// `--path "..."` suffix when the target project is not the current folder.
pub fn path_suffix(explicit: bool, root: &Path) -> String {
    if explicit {
        format!(" --path {}", quote_arg(&strip_verbatim(&root.to_string_lossy())))
    } else {
        String::new()
    }
}

/// Install the Snapback MCP entry for the given clients. Runs entirely in
/// memory/disk without touching any daemon or shell.
pub fn install_mcp_clients(clients: &[Client]) -> (Vec<(String, Option<PathBuf>)>, Vec<(String, String)>) {
    let mut installed = Vec::new();
    let mut errors = Vec::new();
    match McpEnv::resolve() {
        Ok(env) => {
            let mut entries = mcp_config::plan_clients(&env, clients);
            for entry in entries.iter_mut() {
                if entry.status == Some(mcp_config::Status::AlreadyConfigured) {
                    continue;
                }
                if let Some(err) = &entry.error {
                    errors.push((entry.client.label().to_string(), err.clone()));
                    continue;
                }
                if entry.payload.is_some() {
                    match mcp_config::install_entry(entry) {
                        Ok(()) => installed.push((
                            entry.client.label().to_string(),
                            entry.backup_path.clone(),
                        )),
                        Err(err) => errors.push((
                            entry.client.label().to_string(),
                            format!("{err:#}"),
                        )),
                    }
                }
            }
        }
        Err(err) => errors.push(("MCP".to_string(), format!("{err:#}"))),
    }
    (installed, errors)
}

// ------------------------------------------------------------------ requests

pub fn list_projects(include_deleted: bool) -> Result<Vec<ProjectInfo>, String> {
    call_ok(DaemonRequest::ListProjects { include_deleted })
}

pub fn find_project(root: &Path) -> Result<Option<ProjectInfo>, String> {
    let projects = list_projects(false)?;
    Ok(projects
        .into_iter()
        .find(|project| same_path(Path::new(&project.root_path), root)))
}

pub fn list_snapshots(root: &Path, limit: usize) -> Result<Vec<Snapshot>, String> {
    match call_ok::<Vec<Snapshot>>(DaemonRequest::ListSnapshots {
        root_path: root.to_path_buf(),
        limit,
    }) {
        Ok(snapshots) => Ok(snapshots),
        Err(err) if err.contains("belum terdaftar") => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

pub fn list_trash(root: &Path, limit: usize) -> Result<Vec<Snapshot>, String> {
    call_ok(DaemonRequest::ListTrashedSnapshots {
        root_path: root.to_path_buf(),
        limit,
    })
}

pub fn list_runs(root: &Path, limit: usize) -> Result<Vec<RunInfo>, String> {
    call_ok(DaemonRequest::ListRuns {
        root_path: root.to_path_buf(),
        limit,
    })
}

pub fn watch_project(root: &Path) -> Result<ProjectInfo, String> {
    call_ok(DaemonRequest::WatchProject {
        root_path: root.to_path_buf(),
    })
}

pub struct WatchOutcome {
    pub project: ProjectInfo,
    pub initial_checkpoint: bool,
}

/// Watch from the menu. When the project has no snapshots yet, immediately
/// create a "Titik awal" checkpoint so the state before the first change can
/// be restored.
pub fn watch_from_menu(root: &Path, initial_label: &str) -> Result<WatchOutcome, String> {
    let project = watch_project(root)?;
    let mut initial_checkpoint = false;
    if project.snapshot_count == 0 {
        let _: Snapshot = call_ok(DaemonRequest::CreateCheckpoint {
            root_path: root.to_path_buf(),
            source: "manual".to_string(),
            label: Some(initial_label.to_string()),
            run_id: None,
        })?;
        initial_checkpoint = true;
    }
    Ok(WatchOutcome {
        project,
        initial_checkpoint,
    })
}

pub fn unwatch_project(root: &Path) -> Result<(), String> {
    let _: serde_json::Value = call_ok(DaemonRequest::UnwatchProject {
        root_path: root.to_path_buf(),
    })?;
    Ok(())
}

pub fn refresh_watch(root: &Path) -> Result<ProjectInfo, String> {
    call_ok(DaemonRequest::RefreshWatch {
        root_path: root.to_path_buf(),
    })
}

pub fn set_watch_hidden(root: &Path, enabled: bool) -> Result<ProjectInfo, String> {
    call_ok(DaemonRequest::SetWatchHidden {
        root_path: root.to_path_buf(),
        enabled,
    })
}

pub fn create_checkpoint(root: &Path, label: Option<String>) -> Result<Snapshot, String> {
    call_ok(DaemonRequest::CreateCheckpoint {
        root_path: root.to_path_buf(),
        source: "manual".to_string(),
        label,
        run_id: None,
    })
}

pub fn set_pinned(root: &Path, snapshot_id: i64, pinned: bool) -> Result<Snapshot, String> {
    call_ok(DaemonRequest::SetSnapshotPinned {
        root_path: root.to_path_buf(),
        snapshot_id,
        pinned,
    })
}

pub fn set_label(root: &Path, snapshot_id: i64, label: Option<String>) -> Result<Snapshot, String> {
    call_ok(DaemonRequest::SetSnapshotLabel {
        root_path: root.to_path_buf(),
        snapshot_id,
        label,
    })
}

pub fn trash_snapshot(root: &Path, snapshot_id: i64) -> Result<Snapshot, String> {
    call_ok(DaemonRequest::TrashSnapshot {
        root_path: root.to_path_buf(),
        snapshot_id,
    })
}

pub fn restore_trashed(root: &Path, snapshot_id: i64) -> Result<Snapshot, String> {
    call_ok(DaemonRequest::RestoreTrashedSnapshot {
        root_path: root.to_path_buf(),
        snapshot_id,
    })
}

pub fn purge_snapshot(root: &Path, snapshot_id: i64) -> Result<SnapshotPurgeResult, String> {
    call_ok(DaemonRequest::PurgeSnapshot {
        root_path: root.to_path_buf(),
        snapshot_id,
    })
}

pub fn snapshot_diff(root: &Path, snapshot_id: i64) -> Result<SnapshotDiff, String> {
    call_ok(DaemonRequest::GetSnapshotDiff {
        root_path: root.to_path_buf(),
        snapshot_id,
    })
}

pub fn gc() -> Result<GcStats, String> {
    call_ok(DaemonRequest::Gc)
}

pub fn branches(root: &Path) -> Result<GitStatus, String> {
    call_ok(DaemonRequest::ListBranches {
        root_path: root.to_path_buf(),
    })
}

pub fn create_branch(root: &Path, name: &str, switch: bool) -> Result<GitStatus, String> {
    call_ok(DaemonRequest::CreateBranch {
        root_path: root.to_path_buf(),
        name: name.to_string(),
        switch,
    })
}

pub fn switch_branch(root: &Path, name: &str) -> Result<GitStatus, String> {
    call_ok(DaemonRequest::SwitchBranch {
        root_path: root.to_path_buf(),
        name: name.to_string(),
    })
}

pub fn delete_branch(root: &Path, name: &str) -> Result<GitStatus, String> {
    call_ok(DaemonRequest::DeleteBranch {
        root_path: root.to_path_buf(),
        name: name.to_string(),
    })
}

pub fn branch_events(root: &Path, limit: usize) -> Result<Vec<BranchEvent>, String> {
    call_ok(DaemonRequest::ListBranchEvents {
        root_path: root.to_path_buf(),
        limit,
    })
}

pub fn remove_project(root: &Path, permanent: bool) -> Result<(), String> {
    let _: serde_json::Value = call_ok(DaemonRequest::RemoveProject {
        root_path: root.to_path_buf(),
        permanent,
    })?;
    Ok(())
}

pub fn restore_project(root: &Path) -> Result<ProjectInfo, String> {
    call_ok(DaemonRequest::RestoreProject {
        root_path: root.to_path_buf(),
    })
}

#[derive(Clone, Debug)]
pub struct DaemonStatus {
    pub version: String,
    pub pid: u64,
    pub data_dir: String,
    pub project_count: usize,
}

pub fn daemon_status() -> Result<DaemonStatus, String> {
    let data = match call_raw(&DaemonRequest::DaemonStatus)? {
        DaemonResponse::Ok { data } => data,
        DaemonResponse::Err { message } => return Err(message),
        _ => return Err("respons tidak terduga dari daemon".to_string()),
    };
    Ok(DaemonStatus {
        version: data
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("?")
            .to_string(),
        pid: data.get("pid").and_then(|v| v.as_u64()).unwrap_or(0),
        data_dir: data
            .get("data_dir")
            .and_then(|v| v.as_str())
            .unwrap_or("?")
            .to_string(),
        project_count: data
            .get("projects")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0),
    })
}

// ------------------------------------------------------------------ restore

#[derive(Clone, Debug)]
pub struct RestorePlan {
    pub root: PathBuf,
    pub target_snapshot_id: i64,
    pub scope: RestoreScope,
    pub filter_rel_paths: Option<Vec<PathBuf>>,
    pub force_overwrite_conflicts: bool,
    pub ignore_active_edits: bool,
    pub switch_branch: bool,
    pub ignore_branch_mismatch: bool,
    /// True when the target project is not the CLI's current folder.
    pub explicit_path: bool,
    /// Snapshot id the user originally picked (for titles after retries).
    pub label_snapshot_id: i64,
    /// Optional run description for UndoRun confirmations.
    pub run_actor: Option<String>,
}

impl RestorePlan {
    pub fn full(root: PathBuf, snapshot_id: i64, explicit_path: bool) -> Self {
        Self {
            root,
            target_snapshot_id: snapshot_id,
            scope: RestoreScope::FullProject,
            filter_rel_paths: None,
            force_overwrite_conflicts: false,
            ignore_active_edits: false,
            switch_branch: false,
            ignore_branch_mismatch: false,
            explicit_path,
            label_snapshot_id: snapshot_id,
            run_actor: None,
        }
    }

    pub fn files(
        root: PathBuf,
        snapshot_id: i64,
        rel_paths: Vec<PathBuf>,
        explicit_path: bool,
    ) -> Self {
        Self {
            root,
            target_snapshot_id: snapshot_id,
            scope: RestoreScope::OnlyFiles {
                rel_paths: rel_paths.clone(),
            },
            filter_rel_paths: None,
            force_overwrite_conflicts: false,
            ignore_active_edits: false,
            switch_branch: false,
            ignore_branch_mismatch: false,
            explicit_path,
            label_snapshot_id: snapshot_id,
            run_actor: None,
        }
    }

    pub fn undo_run(
        root: PathBuf,
        run_id: &str,
        explicit_path: bool,
        run_actor: Option<String>,
    ) -> Self {
        Self {
            root,
            target_snapshot_id: 0,
            scope: RestoreScope::UndoRun {
                run_id: run_id.to_string(),
            },
            filter_rel_paths: None,
            force_overwrite_conflicts: false,
            ignore_active_edits: false,
            switch_branch: false,
            ignore_branch_mismatch: false,
            explicit_path,
            label_snapshot_id: 0,
            run_actor,
        }
    }

    pub fn command_for_flags(
        &self,
        force: bool,
        switch_branch: bool,
        ignore_branch: bool,
    ) -> String {
        let mut out = String::from("snapback restore");
        match &self.scope {
            RestoreScope::FullProject | RestoreScope::OnlyFiles { .. } => {
                out.push_str(&format!(" {}", self.target_snapshot_id));
            }
            RestoreScope::UndoRun { .. } => {}
        }
        if let RestoreScope::UndoRun { run_id } = &self.scope {
            out.push_str(&format!(" --run {}", quote_arg(run_id)));
        }
        if let RestoreScope::OnlyFiles { rel_paths } = &self.scope {
            let joined = rel_paths
                .iter()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!(" --files {}", quote_arg(&joined)));
        }
        if let Some(filter) = &self.filter_rel_paths {
            let joined = filter
                .iter()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!(" --files {}", quote_arg(&joined)));
        }
        if self.force_overwrite_conflicts || force {
            out.push_str(" --force");
        }
        if self.ignore_active_edits {
            out.push_str(" --ignore-active");
        }
        if self.switch_branch || switch_branch {
            out.push_str(" --switch-branch");
        }
        if self.ignore_branch_mismatch || ignore_branch {
            out.push_str(" --ignore-branch");
        }
        out.push_str(&path_suffix(self.explicit_path, &self.root));
        out
    }

    pub fn equivalent_command(&self) -> String {
        self.command_for_flags(false, false, false)
    }
}

#[derive(Clone, Debug)]
pub enum RestoreOutcome {
    Done(RestoreResult),
    Conflict(Vec<ConflictFile>),
    ActiveEdit { last_activity_ms: u64 },
    BranchMismatch {
        current_branch: Option<String>,
        snapshot_branch: String,
        can_switch: bool,
        message: String,
    },
    Failed(String),
}

pub fn execute_restore(plan: &RestorePlan) -> RestoreOutcome {
    let request = DaemonRequest::Restore {
        root_path: plan.root.clone(),
        target_snapshot_id: plan.target_snapshot_id,
        scope: plan.scope.clone(),
        force_overwrite_conflicts: plan.force_overwrite_conflicts,
        ignore_active_edits: plan.ignore_active_edits,
        filter_rel_paths: plan.filter_rel_paths.clone(),
        switch_branch: plan.switch_branch,
        ignore_branch_mismatch: plan.ignore_branch_mismatch,
    };
    match request_auto(&request) {
        Ok(DaemonResponse::Ok { data }) => match serde_json::from_value::<RestoreResult>(data) {
            Ok(result) => RestoreOutcome::Done(result),
            Err(err) => RestoreOutcome::Failed(format!("gagal membaca respons daemon: {err}")),
        },
        Ok(DaemonResponse::Conflict { conflicts }) => RestoreOutcome::Conflict(conflicts),
        Ok(DaemonResponse::ActiveEditWarning { last_activity_ms }) => {
            RestoreOutcome::ActiveEdit { last_activity_ms }
        }
        Ok(DaemonResponse::BranchMismatch {
            current_branch,
            snapshot_branch,
            can_switch,
            message,
        }) => RestoreOutcome::BranchMismatch {
            current_branch,
            snapshot_branch,
            can_switch,
            message,
        },
        Ok(DaemonResponse::Err { message }) => RestoreOutcome::Failed(message),
        Err(err) => RestoreOutcome::Failed(format!("gagal menghubungi snapbackd: {err}")),
    }
}

// ------------------------------------------------------------------ estimate

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estimate {
    pub writes: usize,
    pub deletes: usize,
}

/// Estimate file changes for a restore without asking the daemon (the protocol
/// has no restore preview). Returns `None` when it cannot be computed
/// (UndoRun, missing manifests/snapshots).
pub fn estimate_restore(
    plan: &RestorePlan,
    snapshots: &[Snapshot],
) -> Option<Estimate> {
    let target = snapshots
        .iter()
        .find(|snapshot| snapshot.id == plan.target_snapshot_id)?;
    let latest = snapshots.first();
    let latest_files: &[snapback_protocol::SnapshotFileEntry] =
        latest.map(|s| s.files.as_slice()).unwrap_or(&[]);

    match &plan.scope {
        RestoreScope::UndoRun { .. } => None,
        RestoreScope::FullProject => {
            let mut writes = 0usize;
            for file in &target.files {
                match latest_files
                    .iter()
                    .find(|other| other.rel_path == file.rel_path)
                {
                    Some(other) if other.blob_hash == file.blob_hash => {}
                    _ => writes += 1,
                }
            }
            let deletes = latest_files
                .iter()
                .filter(|file| {
                    !target
                        .files
                        .iter()
                        .any(|other| other.rel_path == file.rel_path)
                })
                .count();
            Some(Estimate { writes, deletes })
        }
        RestoreScope::OnlyFiles { rel_paths } => {
            let wanted: Vec<String> = rel_paths
                .iter()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect();
            let mut writes = 0usize;
            let mut deletes = 0usize;
            for rel in &wanted {
                let target_file = target.files.iter().find(|f| {
                    f.rel_path.replace('\\', "/") == *rel
                });
                let latest_file = latest_files.iter().find(|f| {
                    f.rel_path.replace('\\', "/") == *rel
                });
                match (target_file, latest_file) {
                    (Some(t), Some(l)) if t.blob_hash == l.blob_hash => {}
                    (Some(_), _) => writes += 1,
                    (None, Some(_)) => deletes += 1,
                    (None, None) => {}
                }
            }
            Some(Estimate { writes, deletes })
        }
    }
}

// ------------------------------------------------------------------ OSC 52

/// Base64 encoder used for OSC 52 clipboard copy (no external dependency).
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut chunks = bytes.chunks_exact(3);
    for chunk in chunks.by_ref() {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | chunk[2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    match chunks.remainder() {
        [a] => {
            let n = (*a as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        [a, b] => {
            let n = ((*a as u32) << 16) | ((*b as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// Copy text via OSC 52 directly to the terminal. The text stays visible on
/// screen so it can also be selected manually.
pub fn copy_osc52(text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let encoded = base64_encode(text.as_bytes());
    let mut stdout = std::io::stdout();
    write!(stdout, "\x1b]52;c;{encoded}\x07")?;
    stdout.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapback_protocol::SnapshotFileEntry;

    fn file(path: &str, hash: &str) -> SnapshotFileEntry {
        SnapshotFileEntry {
            rel_path: path.to_string(),
            blob_hash: hash.to_string(),
            size_bytes: 1,
            is_executable: false,
        }
    }

    fn snapshot(id: i64, files: Vec<SnapshotFileEntry>) -> Snapshot {
        Snapshot {
            id,
            project_id: "p".to_string(),
            run_id: None,
            created_at: 0,
            source: "watcher".to_string(),
            label: None,
            summary: "s".to_string(),
            changed_count: 0,
            is_safety_backup: false,
            pinned: false,
            git_branch: None,
            git_head: None,
            deleted_at: None,
            files,
            changes: Vec::new(),
        }
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn estimate_counts_writes_and_deletes_against_latest() {
        let snapshots = vec![
            snapshot(
                2,
                vec![file("a.txt", "h1"), file("b.txt", "h2"), file("new.txt", "h9")],
            ),
            snapshot(
                1,
                vec![file("a.txt", "h1"), file("b.txt", "h2"), file("c.txt", "h3")],
            ),
        ];
        let plan = RestorePlan::full(PathBuf::from("."), 1, false);
        let est = estimate_restore(&plan, &snapshots).unwrap();
        // b.txt changed in a way not shown here only if hashes differ; target
        // a.txt/b.txt match, new.txt is absent in target, c.txt must return.
        assert_eq!(est.writes, 1);
        assert_eq!(est.deletes, 1);
    }

    #[test]
    fn estimate_for_undo_run_is_unavailable() {
        let snapshots = vec![snapshot(1, vec![file("a", "h")])];
        let plan = RestorePlan::undo_run(PathBuf::from("."), "run-1", false, None);
        assert!(estimate_restore(&plan, &snapshots).is_none());
    }

    #[test]
    fn equivalent_commands_quote_paths_and_flags() {
        let plan = RestorePlan::full(PathBuf::from(r"C:\My Projects\app"), 41, true);
        assert_eq!(
            plan.equivalent_command(),
            r#"snapback restore 41 --path "C:\My Projects\app""#
        );
        let mut plan = RestorePlan::files(
            PathBuf::from("/tmp/app"),
            41,
            vec![PathBuf::from("src/a.rs"), PathBuf::from("b c.txt")],
            false,
        );
        plan.force_overwrite_conflicts = true;
        assert_eq!(
            plan.equivalent_command(),
            r#"snapback restore 41 --files "src/a.rs,b c.txt" --force"#
        );
        let plan = RestorePlan::undo_run(PathBuf::from("/tmp/app"), "run-7", false, None);
        assert_eq!(plan.equivalent_command(), "snapback restore --run run-7");
    }
}
