//! Spawn the real `snapbackd` binary and verify that `DaemonRequest::Shutdown`
//! stops it cleanly and releases the IPC endpoint.

use snapback_daemon::{request_once, IpcError};
use snapback_protocol::{DaemonRequest, DaemonResponse};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Short unique name so the Unix socket path stays under the ~108 byte
/// `sun_path` limit (`<temp>/<name>/data/run/<name>.sock`).
fn unique_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after epoch")
        .as_nanos();
    format!("{prefix}-{:x}-{:x}", std::process::id(), nanos & 0xffff_ffff)
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
fn daemon_stops_after_shutdown_request() {
    let base = std::env::temp_dir().join(unique_name("sbd"));
    let data_dir = base.join("data");
    std::fs::create_dir_all(&data_dir).expect("create test data dir");
    let ipc_name = unique_name("sbdi");

    // Only this test runs inside this integration-test process, so mutating
    // the process environment for the client helper cannot race another test.
    std::env::set_var("SNAPBACK_DATA_DIR", &data_dir);
    std::env::set_var("SNAPBACK_IPC_NAME", &ipc_name);
    std::env::remove_var("SNAPBACK_DAEMON_BIN");

    let child = Command::new(env!("CARGO_BIN_EXE_snapbackd"))
        .env("SNAPBACK_DATA_DIR", &data_dir)
        .env("SNAPBACK_IPC_NAME", &ipc_name)
        .env_remove("SNAPBACK_DAEMON_BIN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn snapbackd");
    let mut child = ChildGuard(child);

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match request_once(&DaemonRequest::Ping) {
            Ok(DaemonResponse::Ok { .. }) => break,
            _ => {
                if let Ok(Some(status)) = child.0.try_wait() {
                    panic!("snapbackd exited before becoming reachable: {status}");
                }
                assert!(Instant::now() < deadline, "snapbackd did not start in time");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    let response = request_once(&DaemonRequest::Shutdown).expect("send Shutdown");
    assert!(
        matches!(response, DaemonResponse::Ok { .. }),
        "unexpected Shutdown response: {response:?}"
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let exit_status = loop {
        match child.0.try_wait().expect("poll snapbackd") {
            Some(status) => break status,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => panic!("snapbackd did not exit after Shutdown"),
        }
    };
    assert!(exit_status.success(), "snapbackd exit status: {exit_status}");

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match request_once(&DaemonRequest::Ping) {
            Err(IpcError::Io(_)) => break,
            other => {
                assert!(
                    Instant::now() < deadline,
                    "Ping still succeeds after shutdown: {other:?}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    #[cfg(unix)]
    {
        let socket = snapback_daemon::socket_path();
        assert!(
            !socket.exists(),
            "Unix socket was not cleaned up: {}",
            socket.display()
        );
    }

    std::env::remove_var("SNAPBACK_DATA_DIR");
    std::env::remove_var("SNAPBACK_IPC_NAME");
    let _ = std::fs::remove_dir_all(&base);
}
