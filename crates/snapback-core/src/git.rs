//! Git-aware helpers: branch status, safe branch operations through the real
//! `git` CLI, and a pure diff function used to detect branch-only events made
//! outside Snapback (e.g. by an AI agent).

use crate::CoreError;
use snapback_protocol::{BranchEventKind, GitBranch, GitStatus};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Lightweight observation of repository branch state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchObservation {
    pub current_branch: Option<String>,
    pub head: Option<String>,
    pub detached: bool,
    pub branches: BTreeMap<String, Option<String>>,
}

impl BranchObservation {
    pub fn from_status(status: &GitStatus) -> Self {
        let branches = status
            .branches
            .iter()
            .map(|b| (b.name.clone(), b.head.clone()))
            .collect();
        Self {
            current_branch: status.current_branch.clone(),
            head: status.head.clone(),
            detached: status.detached,
            branches,
        }
    }
}

/// Pending event produced by comparing two branch observations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingBranchEvent {
    pub kind: BranchEventKind,
    pub branch: String,
    pub previous_branch: Option<String>,
    pub summary: String,
}

fn run_git(root: &Path, args: &[&str]) -> Result<String, CoreError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|err| {
        CoreError::Invalid(format!(
            "gagal menjalankan `git` (pastikan Git terpasang di PATH): {err}"
        ))
    })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let message = if !stderr.is_empty() { stderr } else { stdout };
    Err(CoreError::Invalid(if message.is_empty() {
        format!("git {} gagal", args.join(" "))
    } else {
        message
    }))
}

fn run_git_ok(root: &Path, args: &[&str]) -> Option<String> {
    run_git(root, args).ok()
}

fn normalize_path(path: &Path) -> Option<PathBuf> {
    let canonical = fs::canonicalize(path).ok()?;
    Some(strip_verbatim(canonical))
}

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

/// Find the repository root for `root`, if it is inside a Git work tree.
pub fn repo_root(root: &Path) -> Option<PathBuf> {
    let output = run_git_ok(root, &["rev-parse", "--show-toplevel"])?;
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return None;
    }
    normalize_path(Path::new(trimmed))
}

/// Cheap branch + HEAD lookup used when attaching metadata to snapshots.
/// Returns `None` when the folder is not inside a Git repository.
pub fn snapshot_ref(root: &Path) -> Option<(Option<String>, Option<String>)> {
    if run_git_ok(root, &["rev-parse", "--is-inside-work-tree"])
        .map(|text| text.trim() != "true")
        .unwrap_or(true)
    {
        return None;
    }
    let branch = run_git_ok(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    let head = run_git_ok(root, &["rev-parse", "HEAD"])
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    Some((branch, head))
}

/// Inspect Git branch state. Returns a default non-repo status when Git is
/// unavailable or the folder is not a repository.
pub fn status(root: &Path) -> GitStatus {
    let Some(repo_root) = repo_root(root) else {
        return GitStatus::default();
    };
    let can_manage = match (normalize_path(root), Some(repo_root.clone())) {
        (Some(project), Some(repo)) => project == repo,
        _ => false,
    };
    let branch_text = run_git_ok(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    let detached = branch_text.is_none();
    let head = run_git_ok(root, &["rev-parse", "HEAD"])
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    let dirty = run_git_ok(root, &["status", "--porcelain"])
        .map(|text| !text.trim().is_empty())
        .unwrap_or(false);

    let mut branches = Vec::new();
    if let Some(output) = run_git_ok(
        root,
        &[
            "for-each-ref",
            "--format=%(refname:short)\t%(objectname)",
            "refs/heads",
        ],
    ) {
        for line in output.lines() {
            let mut parts = line.splitn(2, '\t');
            let Some(name) = parts.next().map(str::trim).filter(|n| !n.is_empty()) else {
                continue;
            };
            let sha = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            branches.push(GitBranch {
                name: name.to_string(),
                is_current: branch_text.as_deref() == Some(name),
                head: sha,
            });
        }
    }
    branches.sort_by(|a, b| a.name.cmp(&b.name));

    GitStatus {
        is_repo: true,
        repo_root: Some(repo_root.to_string_lossy().into_owned()),
        can_manage,
        current_branch: branch_text,
        head,
        detached,
        dirty,
        branches,
    }
}

/// Read just the branch observation without listing every branch object hash,
/// used by the lightweight branch monitor.
pub fn observe(root: &Path) -> Option<BranchObservation> {
    let status = status(root);
    if !status.is_repo {
        return None;
    }
    Some(BranchObservation::from_status(&status))
}

/// Compare two branch observations and describe branch-only actions.
/// Initial observation (`previous == None`) never produces events.
pub fn diff_observations(
    previous: Option<&BranchObservation>,
    current: &BranchObservation,
) -> Vec<PendingBranchEvent> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let mut events = Vec::new();

    for name in current.branches.keys() {
        if !previous.branches.contains_key(name) {
            events.push(PendingBranchEvent {
                kind: BranchEventKind::Created,
                branch: name.clone(),
                previous_branch: previous.current_branch.clone(),
                summary: format!("Branch {name} dibuat"),
            });
        }
    }

    let switched = previous.current_branch != current.current_branch
        || previous.detached != current.detached;
    if switched {
        if current.detached {
            let short = current
                .head
                .as_deref()
                .map(|sha| sha.chars().take(7).collect::<String>())
                .unwrap_or_else(|| "?".to_string());
            events.push(PendingBranchEvent {
                kind: BranchEventKind::Detached,
                branch: short.clone(),
                previous_branch: previous.current_branch.clone(),
                summary: match &previous.current_branch {
                    Some(from) => format!("HEAD terlepas di {short} (dari {from})"),
                    None => format!("HEAD terlepas di {short}"),
                },
            });
        } else if let Some(current_branch) = &current.current_branch {
            let previous_label = previous
                .current_branch
                .clone()
                .unwrap_or_else(|| "detached HEAD".to_string());
            events.push(PendingBranchEvent {
                kind: BranchEventKind::Switched,
                branch: current_branch.clone(),
                previous_branch: previous.current_branch.clone(),
                summary: format!("Pindah branch: {previous_label} → {current_branch}"),
            });
        }
    }

    for name in previous.branches.keys() {
        if !current.branches.contains_key(name) {
            events.push(PendingBranchEvent {
                kind: BranchEventKind::Deleted,
                branch: name.clone(),
                previous_branch: previous.current_branch.clone(),
                summary: format!("Branch {name} dihapus"),
            });
        }
    }

    events
}

fn validate_branch_name(root: &Path, name: &str) -> Result<String, CoreError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(CoreError::Invalid("nama branch tidak boleh kosong".into()));
    }
    if clean.starts_with('-') {
        return Err(CoreError::Invalid(format!(
            "nama branch tidak valid: {clean}"
        )));
    }
    run_git(root, &["check-ref-format", "--branch", clean]).map_err(|_| {
        CoreError::Invalid(format!(
            "nama branch tidak valid: {clean} (gunakan huruf/angka, -, _, /)"
        ))
    })?;
    Ok(clean.to_string())
}

fn ensure_manageable(root: &Path) -> Result<GitStatus, CoreError> {
    let status = status(root);
    if !status.is_repo {
        return Err(CoreError::Invalid(
            "folder proyek ini bukan repositori Git".into(),
        ));
    }
    if !status.can_manage {
        return Err(CoreError::Invalid(format!(
            "kelola branch hanya tersedia saat folder proyek adalah root repositori Git (root repo: {})",
            status.repo_root.as_deref().unwrap_or("?")
        )));
    }
    Ok(status)
}

pub fn create_branch(root: &Path, name: &str, switch: bool) -> Result<GitStatus, CoreError> {
    ensure_manageable(root)?;
    let branch = validate_branch_name(root, name)?;
    if switch {
        run_git(root, &["switch", "-c", &branch])?;
    } else {
        run_git(root, &["branch", &branch])?;
    }
    Ok(status(root))
}

pub fn switch_branch(root: &Path, name: &str) -> Result<GitStatus, CoreError> {
    ensure_manageable(root)?;
    let branch = validate_branch_name(root, name)?;
    let before = status(root);
    if before.current_branch.as_deref() == Some(branch.as_str()) {
        return Ok(before);
    }
    if !before.branches.iter().any(|b| b.name == branch) {
        return Err(CoreError::Invalid(format!(
            "branch {branch} tidak ditemukan"
        )));
    }
    run_git(root, &["switch", &branch])?;
    Ok(status(root))
}

pub fn delete_branch(root: &Path, name: &str) -> Result<GitStatus, CoreError> {
    let before = ensure_manageable(root)?;
    let branch = validate_branch_name(root, name)?;
    if before.current_branch.as_deref() == Some(branch.as_str()) {
        return Err(CoreError::Invalid(format!(
            "tidak dapat menghapus branch yang sedang aktif: {branch}"
        )));
    }
    if !before.branches.iter().any(|b| b.name == branch) {
        return Err(CoreError::Invalid(format!(
            "branch {branch} tidak ditemukan"
        )));
    }
    // `-d` only deletes merged branches and never forces; Git's own refusal
    // message is passed through to the user.
    run_git(root, &["branch", "-d", &branch])?;
    Ok(status(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(current: Option<&str>, branches: &[&str]) -> BranchObservation {
        BranchObservation {
            current_branch: current.map(ToOwned::to_owned),
            head: Some("abcdef1234567890".to_string()),
            detached: current.is_none(),
            branches: branches
                .iter()
                .map(|name| (name.to_string(), Some("abcdef1234567890".to_string())))
                .collect(),
        }
    }

    #[test]
    fn diff_detects_create_switch_delete() {
        let main = obs(Some("main"), &["main"]);
        let feature = obs(Some("fitur"), &["main", "fitur"]);
        let events = diff_observations(Some(&main), &feature);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, BranchEventKind::Created);
        assert_eq!(events[0].branch, "fitur");
        assert_eq!(events[1].kind, BranchEventKind::Switched);
        assert_eq!(events[1].branch, "fitur");
        assert_eq!(events[1].previous_branch.as_deref(), Some("main"));

        let events = diff_observations(Some(&feature), &main);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, BranchEventKind::Switched);
        assert_eq!(events[1].kind, BranchEventKind::Deleted);
        assert_eq!(events[1].branch, "fitur");
    }

    #[test]
    fn diff_initial_and_noop_are_silent() {
        let main = obs(Some("main"), &["main"]);
        assert!(diff_observations(None, &main).is_empty());
        assert!(diff_observations(Some(&main), &main).is_empty());
    }

    #[test]
    fn diff_detects_detached_head() {
        let main = obs(Some("main"), &["main"]);
        let detached = obs(None, &["main"]);
        let events = diff_observations(Some(&main), &detached);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, BranchEventKind::Detached);
        assert_eq!(events[0].previous_branch.as_deref(), Some("main"));
    }
}
