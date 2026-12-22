//! Data directory, IPC endpoint naming and daemon single-instance lock.

use interprocess::local_socket::GenericNamespaced;
#[cfg(unix)]
use interprocess::local_socket::GenericFilePath;
#[cfg(unix)]
use std::os::unix::fs::FileTypeExt;
use interprocess::local_socket::{prelude::*, Name};
#[cfg(unix)]
use snapback_core::resolve_data_dir;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

/// Base name for the daemon's local IPC endpoint. Can be overridden with
/// `SNAPBACK_IPC_NAME` (useful for tests / multiple isolated instances).
pub fn ipc_endpoint() -> String {
    if let Ok(custom) = std::env::var("SNAPBACK_IPC_NAME") {
        let custom = custom.trim();
        if !custom.is_empty() {
            return custom.to_string();
        }
    }
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".to_string());
    let sanitized: String = user
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("snapbackd-{sanitized}")
}

/// Filesystem path of the Unix domain socket (Unix only; Windows uses a named pipe).
#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    let data_dir = resolve_data_dir();
    let endpoint = ipc_endpoint();
    if endpoint.contains('/') || endpoint.starts_with('.') {
        let candidate = PathBuf::from(&endpoint);
        if candidate.is_absolute() || endpoint.contains('/') {
            return candidate;
        }
    }
    data_dir.join("run").join(format!("{endpoint}.sock"))
}

/// Resolve the interprocess socket name for this platform.
pub fn socket_name() -> io::Result<Name<'static>> {
    #[cfg(windows)]
    {
        let endpoint = ipc_endpoint();
        endpoint
            .to_ns_name::<GenericNamespaced>()
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err.to_string()))
    }
    #[cfg(unix)]
    {
        let path = socket_path();
        let text = path.to_string_lossy().into_owned();
        text.to_fs_name::<GenericFilePath>()
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err.to_string()))
    }
}

/// Outcome of trying to acquire the single-instance daemon lock.
pub enum LockOutcome {
    Acquired(File),
    AlreadyRunning,
}

/// Acquire the per-user daemon lock file (`<data_dir>/run/daemon.lock`).
/// The lock is advisory and released automatically by the OS on process exit,
/// so stale locks after a crash never block a new daemon.
pub fn acquire_daemon_lock(data_dir: &Path) -> io::Result<LockOutcome> {
    let run_dir = data_dir.join("run");
    fs::create_dir_all(&run_dir)?;
    let lock_path = run_dir.join("daemon.lock");
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;

    match file.try_lock() {
        Ok(()) => {
            let _ = file.set_len(0);
            let _ = writeln!(file, "pid={}", std::process::id());
            let _ = file.flush();
            let _ = fs::write(run_dir.join("daemon.pid"), std::process::id().to_string());
            Ok(LockOutcome::Acquired(file))
        }
        Err(TryLockError::WouldBlock) => Ok(LockOutcome::AlreadyRunning),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// Best-effort cleanup of the Unix socket file before binding.
#[cfg(unix)]
pub fn cleanup_stale_socket() {
    let path = socket_path();
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_socket() || meta.is_file() {
            let _ = fs::remove_file(&path);
        }
    }
}

#[cfg(not(unix))]
pub fn cleanup_stale_socket() {}
