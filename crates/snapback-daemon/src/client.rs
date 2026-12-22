//! Synchronous IPC client helpers and daemon auto-start.

use crate::paths::socket_name;
use interprocess::local_socket::{prelude::*, Stream};
use snapback_protocol::{DaemonRequest, DaemonResponse};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("kesalahan IO IPC: {0}")]
    Io(#[from] io::Error),
    #[error("kesalahan JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("respon daemon tidak dikenali: {0}")]
    Protocol(String),
    #[error("snapbackd tidak dapat dihubungi: {0}")]
    Unavailable(String),
    #[error("gagal menjalankan snapbackd: {0}")]
    StartFailed(String),
    #[error("timeout menunggu snapbackd siap")]
    Timeout,
}

/// Send one request over a fresh IPC connection and read one response line.
pub fn request_once(request: &DaemonRequest) -> Result<DaemonResponse, IpcError> {
    let name = socket_name()?;
    let mut conn = Stream::connect(name)?;
    let mut payload = serde_json::to_string(request)?;
    payload.push('\n');
    conn.write_all(payload.as_bytes())?;
    conn.flush()?;

    let mut reader = BufReader::new(conn);
    let mut line = String::new();
    let read = reader.read_line(&mut line)?;
    if read == 0 {
        return Err(IpcError::Protocol(
            "daemon menutup koneksi tanpa mengirim respons".to_string(),
        ));
    }
    let response: DaemonResponse = serde_json::from_str(line.trim())?;
    Ok(response)
}

/// Send a request, auto-starting `snapbackd` in the background when needed.
pub fn request_auto(request: &DaemonRequest) -> Result<DaemonResponse, IpcError> {
    match request_once(request) {
        Ok(response) => return Ok(response),
        Err(IpcError::Io(_)) => {}
        Err(err) => return Err(err),
    }

    spawn_daemon_process()?;

    let deadline = Instant::now() + Duration::from_secs(12);
    #[allow(unused_assignments)]
    let mut last_error: Option<String> = None;
    loop {
        match request_once(request) {
            Ok(response) => return Ok(response),
            Err(IpcError::Io(err)) => last_error = Some(err.to_string()),
            Err(err) => return Err(err),
        }
        if Instant::now() >= deadline {
            return Err(IpcError::Unavailable(format!(
                "snapbackd tidak siap setelah 12 detik ({})",
                last_error.unwrap_or_else(|| "tidak diketahui".to_string())
            )));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// Ensure a daemon is reachable, auto-starting it if required.
pub fn ensure_daemon_running() -> Result<(), IpcError> {
    match request_once(&DaemonRequest::Ping) {
        Ok(DaemonResponse::Ok { .. }) => return Ok(()),
        Ok(other) => {
            return Err(IpcError::Protocol(format!(
                "respons ping tidak terduga: {other:?}"
            )))
        }
        Err(IpcError::Io(_)) => {}
        Err(err) => return Err(err),
    }
    spawn_daemon_process()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match request_once(&DaemonRequest::Ping) {
            Ok(DaemonResponse::Ok { .. }) => return Ok(()),
            Ok(other) => {
                return Err(IpcError::Protocol(format!(
                    "respons ping tidak terduga: {other:?}"
                )))
            }
            Err(IpcError::Io(_)) => {}
            Err(err) => return Err(err),
        }
        if Instant::now() >= deadline {
            return Err(IpcError::Timeout);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// Spawn the daemon in a detached background process.
pub fn spawn_daemon_process() -> Result<(), IpcError> {
    let mut command = daemon_command()?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    let mut child = spawn_detached_windows(&mut command)?;
    #[cfg(unix)]
    let mut child = {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        command
            .spawn()
            .map_err(|err| IpcError::StartFailed(err.to_string()))?
    };
    // Reap the child if it exits quickly (e.g. another daemon won the lock).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Spawn the daemon detached on Windows without leaking the caller's stdio pipes.
///
/// `CreateProcess` hands every handle flagged inheritable to the child. When our
/// own stdin/stdout/stderr are pipes (shell pipelines, MCP hosts, script
/// runners), the long-lived daemon would inherit the write ends and the caller
/// would never observe EOF after we exit. Clearing the inherit flag on our std
/// handles around the spawn keeps the daemon from holding them.
#[cfg(windows)]
fn spawn_detached_windows(command: &mut Command) -> Result<std::process::Child, IpcError> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::{
        GetHandleInformation, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    command.creation_flags(0x0800_0000 | 0x0000_0200);

    struct Saved(Vec<HANDLE>);
    impl Drop for Saved {
        fn drop(&mut self) {
            for &handle in &self.0 {
                // SAFETY: handle came from GetStdHandle and was valid when saved.
                unsafe {
                    let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
                }
            }
        }
    }

    let mut saved = Saved(Vec::new());
    for std_id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle has no preconditions and returns a borrowed handle.
        let handle = unsafe { GetStdHandle(std_id) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            continue;
        }
        let mut flags = 0u32;
        // SAFETY: valid handle and out-pointer.
        let ok = unsafe { GetHandleInformation(handle, &mut flags) };
        if ok != 0 && flags & HANDLE_FLAG_INHERIT != 0 {
            // SAFETY: valid handle; clears only the inherit flag.
            let cleared = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
            if cleared != 0 {
                saved.0.push(handle);
            }
        }
    }

    let result = command
        .spawn()
        .map_err(|err| IpcError::StartFailed(err.to_string()));
    drop(saved);
    result
}

fn daemon_command() -> Result<Command, IpcError> {
    if let Ok(bin) = std::env::var("SNAPBACK_DAEMON_BIN") {
        let bin = bin.trim();
        if !bin.is_empty() {
            return Ok(Command::new(bin));
        }
    }

    let exe = std::env::current_exe().map_err(|err| IpcError::StartFailed(err.to_string()))?;
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if stem == "snapbackd" {
        return Ok(Command::new(exe));
    }

    if let Some(dir) = exe.parent() {
        for candidate in ["snapbackd.exe", "snapbackd"] {
            let path = dir.join(candidate);
            if path.is_file() {
                return Ok(Command::new(path));
            }
        }
    }

    // Desktop bundle: the `snapback` CLI/daemon sidecar sits next to the app.
    if stem != "snapback" {
        if let Some(dir) = exe.parent() {
            for candidate in ["snapback.exe", "snapback"] {
                let path = dir.join(candidate);
                if path.is_file() {
                    let mut command = Command::new(path);
                    command.arg("daemon");
                    return Ok(command);
                }
            }
        }
        if let Ok(bin) = std::env::var("SNAPBACK_BIN") {
            let bin = bin.trim();
            if !bin.is_empty() {
                let mut command = Command::new(bin);
                command.arg("daemon");
                return Ok(command);
            }
        }
    }

    // Single-binary mode: `snapback daemon` runs the daemon in the foreground.
    let mut command = Command::new(exe);
    command.arg("daemon");
    Ok(command)
}
