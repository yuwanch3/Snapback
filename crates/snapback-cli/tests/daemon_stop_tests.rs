//! CLI coverage for `snapback daemon --stop`.

use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn snapback_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_snapback"))
}

/// Short unique name so the Unix socket path stays under the ~108 byte
/// `sun_path` limit (`<temp>/<name>/data/run/<name>.sock`).
fn unique_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after epoch")
        .as_nanos();
    format!(
        "{prefix}-{:x}-{:x}{:x}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst),
        nanos & 0xffff_ffff
    )
}

struct TestEnv {
    base: PathBuf,
    data_dir: PathBuf,
    ipc_name: String,
    missing_daemon_bin: PathBuf,
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl TestEnv {
    fn new() -> Self {
        let base = std::env::temp_dir().join(unique_name("sbc"));
        let data_dir = base.join("data");
        Self {
            missing_daemon_bin: base.join("missing"),
            base,
            data_dir,
            ipc_name: unique_name("sbci"),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(snapback_bin());
        cmd.args(args)
            .env("SNAPBACK_DATA_DIR", &self.data_dir)
            .env("SNAPBACK_IPC_NAME", &self.ipc_name)
            .env("SNAPBACK_DAEMON_BIN", &self.missing_daemon_bin)
            .env_remove("RUST_LOG")
            .stdin(Stdio::null());
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run snapback")
    }

    fn pid_file(&self) -> PathBuf {
        self.data_dir.join("run").join("daemon.pid")
    }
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
fn stop_without_daemon_prints_message_and_does_not_start_one() {
    let env = TestEnv::new();
    let output = env.run(&["daemon", "--stop"]);
    assert!(
        output.status.success(),
        "daemon --stop without daemon must exit 0; status={:?} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("tidak sedang berjalan"),
        "expected not-running message, stdout={stdout}"
    );
    // request_once must never touch the lock/pid files or spawn the daemon.
    assert!(
        !env.pid_file().exists(),
        "daemon --stop must not start a daemon (pid file exists)"
    );
    assert!(
        !env.data_dir.join("run").join("daemon.lock").exists(),
        "daemon --stop must not acquire the daemon lock"
    );
}

#[test]
fn stop_shuts_down_running_daemon() {
    let env = TestEnv::new();
    let child = env
        .command(&["daemon"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn snapback daemon");
    let mut child = ChildGuard(child);

    // Wait until the foreground daemon answers Ping. `status` uses request_auto,
    // but the missing SNAPBACK_DAEMON_BIN makes any accidental spawn fail fast.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = env.run(&["daemon", "--status"]);
        if status.status.success() {
            break;
        }
        if let Ok(Some(exit)) = child.0.try_wait() {
            panic!("snapback daemon exited early: {exit}");
        }
        assert!(Instant::now() < deadline, "daemon did not become reachable");
        std::thread::sleep(Duration::from_millis(50));
    }

    let output = env.run(&["daemon", "--stop"]);
    assert!(
        output.status.success(),
        "daemon --stop must exit 0; status={:?} stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("dihentikan"),
        "expected stop confirmation, stdout={}",
        String::from_utf8_lossy(&output.stdout)
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let exit = loop {
        match child.0.try_wait().expect("poll daemon child") {
            Some(status) => break status,
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => panic!("daemon child did not exit after daemon --stop"),
        }
    };
    assert!(exit.success(), "daemon exit status: {exit}");

    let again = env.run(&["daemon", "--stop"]);
    assert!(
        again.status.success(),
        "second daemon --stop must exit 0; stderr={}",
        String::from_utf8_lossy(&again.stderr)
    );
    assert!(
        String::from_utf8_lossy(&again.stdout).contains("tidak sedang berjalan"),
        "second daemon --stop must report not running, stdout={}",
        String::from_utf8_lossy(&again.stdout)
    );
}
