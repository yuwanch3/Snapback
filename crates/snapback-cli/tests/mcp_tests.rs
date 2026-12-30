//! End-to-end MCP protocol tests: spawn the real `snapback mcp` binary over
//! stdio, with an isolated data dir, IPC endpoint and auto-started daemon.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn snapback_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_snapback"))
}

struct TestEnv {
    _tmp: TempDir,
    data_dir: PathBuf,
    project: PathBuf,
    ipc_name: String,
}

impl TestEnv {
    fn new() -> Self {
        let tmp = TempDir::new().expect("temp dir");
        let data_dir = tmp.path().join("data");
        let project = tmp.path().join("project");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let ipc_name = format!(
            "snapback-test-{}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            nanos
        );
        Self {
            _tmp: tmp,
            data_dir,
            project,
            ipc_name,
        }
    }

    fn write(&self, rel: &str, content: &str) {
        let path = self.project.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.project.join(rel)).unwrap()
    }

    fn base_mcp_command(&self) -> Command {
        let mut cmd = Command::new(snapback_bin());
        cmd.arg("mcp")
            .current_dir(&self.project)
            .env("SNAPBACK_DATA_DIR", &self.data_dir)
            .env("SNAPBACK_IPC_NAME", &self.ipc_name)
            .env_remove("SNAPBACK_PROJECT_PATH")
            .env_remove("SNAPBACK_MCP_AUTO_RUN")
            .env_remove("RUST_LOG")
            .env_remove("SNAPBACK_DAEMON_BIN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn spawn_mcp(&self) -> McpClient {
        let mut cmd = self.base_mcp_command();
        cmd.env("SNAPBACK_MCP_AUTO_ACTIVATE", "0");
        McpClient::spawn(cmd)
    }

    fn spawn_mcp_with_auto(&self) -> McpClient {
        let mut cmd = self.base_mcp_command();
        cmd.env_remove("SNAPBACK_MCP_AUTO_ACTIVATE");
        McpClient::spawn(cmd)
    }

    fn spawn_mcp_with_env(&self, envs: &[(&str, &str)]) -> McpClient {
        let mut cmd = self.base_mcp_command();
        for (key, value) in envs {
            cmd.env(key, value);
        }
        McpClient::spawn(cmd)
    }

    fn try_cli_json(&self, args: &[&str]) -> Option<Value> {
        let output = Command::new(snapback_bin())
            .args(args)
            .current_dir(&self.project)
            .env("SNAPBACK_DATA_DIR", &self.data_dir)
            .env("SNAPBACK_IPC_NAME", &self.ipc_name)
            .env_remove("RUST_LOG")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice(&output.stdout).ok()
    }

    fn stop_daemon(&self) {
        stop_daemon_at(&self.data_dir);
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        self.stop_daemon();
    }
}

fn stop_daemon_at(data_dir: &Path) {
    let pid_file = data_dir.join("run").join("daemon.pid");
    let Ok(text) = std::fs::read_to_string(&pid_file) else {
        return;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return;
    };
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    // Give the OS a moment to release the lock/pipe.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while pid_file.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(30));
    }
}

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl McpClient {
    fn spawn(mut cmd: Command) -> Self {
        let mut child = cmd.spawn().expect("spawn snapback mcp");
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = BufReader::new(child.stdout.take().expect("stdout piped"));
        Self {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 0,
        }
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    fn send(&mut self, message: &Value) {
        self.send_raw(&serde_json::to_string(message).unwrap());
    }

    fn read_line(&mut self) -> String {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).expect("read stdout line");
        assert!(read > 0, "MCP server closed stdout unexpectedly");
        line.trim().to_string()
    }

    fn read_json(&mut self) -> Value {
        let line = self.read_line();
        serde_json::from_str(&line).unwrap_or_else(|err| panic!("stdout bukan JSON-RPC valid: {err}: {line:?}"))
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        let response = self.read_json();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id, "id respons harus sama: {response}");
        response
    }

    fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "snapback-test", "version": "0.1.0" }
            }),
        );
        assert!(response.get("result").is_some(), "initialize gagal: {response}");
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        response
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Value {
        let response = self.request("tools/call", json!({ "name": name, "arguments": args }));
        assert!(
            response.get("result").is_some(),
            "tools/call {name} harus mengembalikan result: {response}"
        );
        let result = response["result"].clone();
        assert!(
            result["content"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
            "result.content harus berisi minimal satu item teks: {result}"
        );
        assert_eq!(result["content"][0]["type"], "text");
        result
    }

    fn close(mut self) {
        self.stdin.take();
        let status = self.child.wait().expect("wait MCP process");
        assert!(status.success(), "MCP server keluar dengan status {status:?}");
    }

    fn kill_hard(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.stdin.take();
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn handshake_and_tools_list_are_pure_jsonrpc_on_stdout() {
    let env = TestEnv::new();
    let mut mcp = env.spawn_mcp();

    let init = mcp.initialize();
    let result = &init["result"];
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "snapback");
    assert_eq!(result["capabilities"]["tools"]["listChanged"], false);

    let listed = mcp.request("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for expected in [
        "snapback_checkpoint",
        "snapback_begin_run",
        "snapback_end_run",
        "snapback_list",
        "snapback_runs",
        "snapback_diff",
        "snapback_status",
        "snapback_restore",
    ] {
        assert!(names.contains(&expected), "tool {expected} hilang dari {names:?}");
    }
    let read_only = [
        "snapback_list",
        "snapback_runs",
        "snapback_diff",
        "snapback_status",
    ];
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["description"].as_str().map(|d| !d.is_empty()).unwrap_or(false));
        let name = tool["name"].as_str().unwrap();
        let annotations = &tool["annotations"];
        assert_eq!(
            annotations["readOnlyHint"],
            json!(read_only.contains(&name)),
            "readOnlyHint salah untuk {name}"
        );
        assert_eq!(
            annotations["destructiveHint"],
            json!(name == "snapback_restore"),
            "destructiveHint salah untuk {name}"
        );
        assert_eq!(annotations["idempotentHint"], json!(read_only.contains(&name)));
        assert_eq!(annotations["openWorldHint"], json!(false));
        assert!(annotations["title"].as_str().map(|t| !t.is_empty()).unwrap_or(false));
    }

    // Ping works after initialize (it did not require initialization, but must respond).
    let ping = mcp.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    mcp.close();
}

#[test]
fn protocol_errors_are_clear_jsonrpc_errors() {
    let env = TestEnv::new();
    let mut mcp = env.spawn_mcp();
    mcp.initialize();

    // Parse error.
    mcp.send_raw("{not json");
    let parse_err = mcp.read_json();
    assert_eq!(parse_err["error"]["code"], -32700);
    assert!(parse_err["error"]["message"].as_str().unwrap().contains("Parse error"));

    // Unknown method.
    let unknown = mcp.request("does/not/exist", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);

    // Unknown tool.
    let tool = mcp.request("tools/call", json!({ "name": "nope", "arguments": {} }));
    assert_eq!(tool["error"]["code"], -32602);

    // Missing project_path.
    let missing = mcp.request("tools/call", json!({ "name": "snapback_list", "arguments": {} }));
    assert_eq!(missing["error"]["code"], -32602);
    assert!(missing["error"]["message"].as_str().unwrap().contains("project_path"));

    // Nonexistent project_path -> clear Invalid params error.
    let bogus = mcp.call_tool_error("snapback_list", json!({ "project_path": env.project.join("missing") }));
    assert_eq!(bogus["error"]["code"], -32602);
    let message = bogus["error"]["message"].as_str().unwrap();
    assert!(message.contains("project_path tidak ditemukan"), "pesan tidak jelas: {message}");

    // project_path pointing at a file, not a folder.
    let file = env.project.join("a.txt");
    std::fs::write(&file, "hi").unwrap();
    let not_dir = mcp.call_tool_error("snapback_list", json!({ "project_path": file }));
    assert_eq!(not_dir["error"]["code"], -32602);
    assert!(not_dir["error"]["message"].as_str().unwrap().contains("bukan folder"));

    // Notifications never receive a response: the next response must belong
    // to the following request.
    mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": {} }));
    let ping = mcp.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    mcp.close();
}

impl McpClient {
    fn call_tool_error(&mut self, name: &str, args: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": args },
        }));
        let response = self.read_json();
        assert_eq!(response["id"], id);
        response
    }
}

#[test]
fn checkpoint_list_restore_conflict_and_force_flow() {
    let env = TestEnv::new();
    env.write("src/app.txt", "versi satu");
    env.write("README.md", "dokumentasi awal");

    let mut mcp = env.spawn_mcp();
    mcp.initialize();

    // 1) Checkpoint baseline.
    let cp1 = mcp.call_tool(
        "snapback_checkpoint",
        json!({ "project_path": env.project, "reason": "Sebelum eksperimen" }),
    );
    assert_eq!(cp1["isError"], false);
    let snap1 = &cp1["structuredContent"];
    let snap1_id = snap1["id"].as_i64().expect("snapshot id");
    assert_eq!(snap1["label"], "Sebelum eksperimen");
    assert_eq!(snap1["source"], "mcp:snapback-test");
    assert!(snap1["summary"].as_str().unwrap().contains("file"));
    assert!(cp1["content"][0]["text"].as_str().unwrap().contains(&format!("#{snap1_id}")));

    // 2) Change files, checkpoint again.
    env.write("src/app.txt", "versi dua");
    env.write("src/new.txt", "file baru");
    let cp2 = mcp.call_tool("snapback_checkpoint", json!({ "project_path": env.project }));
    let snap2 = &cp2["structuredContent"];
    assert_eq!(snap2["id"].as_i64().unwrap() > snap1_id, true);
    let changes = snap2["changes"].as_array().unwrap();
    assert!(changes.iter().any(|c| c["rel_path"] == "src/app.txt" && c["kind"] == "modified"));
    assert!(changes.iter().any(|c| c["rel_path"] == "src/new.txt" && c["kind"] == "added"));

    // 3) List snapshots.
    let listed = mcp.call_tool("snapback_list", json!({ "project_path": env.project, "limit": 10 }));
    assert_eq!(listed["isError"], false);
    let snaps = listed["structuredContent"]["snapshots"].as_array().unwrap();
    assert!(snaps.len() >= 2);
    assert!(listed["content"][0]["text"].as_str().unwrap().contains("Sebelum eksperimen"));

    // 4) FullProject restore to snap1 is a time-machine rollback: it succeeds
    //    (with a mandatory safety backup), reverts tracked files, and removes
    //    files that only existed in later snapshots.
    let restored = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "snapshot_id": snap1_id,
            "scope": { "type": "full_project" },
            "ignore_active_edits": true
        }),
    );
    assert_eq!(restored["isError"], false, "restore full_project gagal: {restored}");
    assert_eq!(env.read("src/app.txt"), "versi satu");
    assert_eq!(env.read("README.md"), "dokumentasi awal");
    assert!(!env.project.join("src/new.txt").exists());
    let data = &restored["structuredContent"];
    assert!(data["safety_backup_id"].as_i64().is_some());
    assert!(data["post_restore_snapshot_id"].as_i64().is_some());
    let text = restored["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("[Snapback]"));
    assert!(text.contains("src/app.txt"));
    assert!(data["message_for_ai"].as_str().unwrap().contains("[Snapback]"));

    // 5) only_files scope on a later snapshot: only the selected file moves.
    let cp_after = mcp.call_tool("snapback_checkpoint", json!({ "project_path": env.project }));
    let after_id = cp_after["structuredContent"]["id"].as_i64().unwrap();
    env.write("src/app.txt", "ubah lagi");
    env.write("README.md", "dokumentasi berubah");
    let only = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "snapshot_id": after_id,
            "scope": { "type": "only_files", "rel_paths": ["src/app.txt"] },
            "ignore_active_edits": true
        }),
    );
    assert_eq!(only["isError"], false, "restore only_files gagal: {only}");
    assert_eq!(env.read("src/app.txt"), "versi satu");
    // README.md was not selected, so it stays at its newer content.
    assert_eq!(env.read("README.md"), "dokumentasi berubah");

    // 6) Conflict detection applies to undo_run: a run edits README.md, the
    //    user edits it again afterwards, so undoing the run must refuse first.
    let run = mcp.call_tool(
        "snapback_begin_run",
        json!({ "project_path": env.project, "actor": "opencode/test", "task_summary": "Ubah README" }),
    );
    let run_id = run["structuredContent"]["id"].as_str().unwrap().to_string();
    env.write("README.md", "dokumentasi oleh agent");
    let ended = mcp.call_tool("snapback_end_run", json!({ "run_id": run_id }));
    assert_eq!(ended["isError"], false);
    env.write("README.md", "dokumentasi milik user sesudahnya");

    let conflict = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "scope": { "type": "undo_run", "run_id": run_id },
            "ignore_active_edits": true
        }),
    );
    assert_eq!(conflict["isError"], true, "undo_run harus melaporkan konflik: {conflict}");
    assert_eq!(conflict["structuredContent"]["status"], "conflict");
    let conflicts = conflict["structuredContent"]["conflicts"].as_array().unwrap();
    assert!(conflicts.iter().any(|c| c["rel_path"] == "README.md"));
    assert_eq!(env.read("README.md"), "dokumentasi milik user sesudahnya");
    assert!(conflict["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("force_overwrite_conflicts=true"));

    // 7) Retry with force -> the run is undone and README.md returns to the
    //    content it had when the run started.
    let forced = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "scope": { "type": "undo_run", "run_id": run_id },
            "force_overwrite_conflicts": true,
            "ignore_active_edits": true
        }),
    );
    assert_eq!(forced["isError"], false, "undo_run paksa gagal: {forced}");
    assert_eq!(env.read("README.md"), "dokumentasi berubah");

    mcp.close();
    env.stop_daemon();
}

#[test]
fn begin_run_end_run_and_undo_selected_run() {
    let env = TestEnv::new();
    env.write("main.py", "print('base')\n");

    let mut mcp = env.spawn_mcp();
    mcp.initialize();

    // Run A edits main.py, run B edits other.txt.
    let run_a = mcp.call_tool(
        "snapback_begin_run",
        json!({ "project_path": env.project, "actor": "opencode/main", "task_summary": "Ubah pesan" }),
    );
    assert_eq!(run_a["isError"], false);
    let run_a_id = run_a["structuredContent"]["id"].as_str().unwrap().to_string();
    assert_eq!(run_a["structuredContent"]["active"], true);
    env.write("main.py", "print('diubah A')\n");

    let run_b = mcp.call_tool(
        "snapback_begin_run",
        json!({
            "project_path": env.project,
            "actor": "opencode/helper",
            "task_summary": "Tambah utilitas",
            "parent_run_id": run_a_id
        }),
    );
    let run_b_id = run_b["structuredContent"]["id"].as_str().unwrap().to_string();
    env.write("util.py", "def helper():\n    return 1\n");

    let ended_b = mcp.call_tool("snapback_end_run", json!({ "run_id": run_b_id }));
    assert_eq!(ended_b["isError"], false);
    assert_eq!(ended_b["structuredContent"]["active"], false);
    let touched_b = ended_b["structuredContent"]["touched_files"].as_array().unwrap();
    assert!(touched_b.iter().any(|c| c["rel_path"] == "util.py"));

    let ended_a = mcp.call_tool("snapback_end_run", json!({ "run_id": run_a_id }));
    assert_eq!(ended_a["structuredContent"]["active"], false);
    let touched_a = ended_a["structuredContent"]["touched_files"].as_array().unwrap();
    assert!(touched_a.iter().any(|c| c["rel_path"] == "main.py"));

    // Undo only run B: util.py disappears, main.py keeps run A's change.
    let undo_b = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "scope": { "type": "undo_run", "run_id": run_b_id },
            "ignore_active_edits": true
        }),
    );
    assert_eq!(undo_b["isError"], false, "undo run B gagal: {undo_b}");
    assert!(!env.project.join("util.py").exists());
    assert_eq!(env.read("main.py"), "print('diubah A')\n");

    // Undo run A too.
    let undo_a = mcp.call_tool(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "scope": { "type": "undo_run", "run_id": run_a_id },
            "ignore_active_edits": true
        }),
    );
    assert_eq!(undo_a["isError"], false, "undo run A gagal: {undo_a}");
    assert_eq!(env.read("main.py"), "print('base')\n");

    // Unknown run id -> daemon error surfaces as JSON-RPC error.
    let bad = mcp.call_tool_error(
        "snapback_restore",
        json!({
            "project_path": env.project,
            "scope": { "type": "undo_run", "run_id": "tidak-ada" },
            "ignore_active_edits": true
        }),
    );
    assert!(bad.get("error").is_some(), "harus error JSON-RPC: {bad}");
    assert_eq!(bad["error"]["code"], -32000);

    mcp.close();
    env.stop_daemon();
}

#[test]
fn mcp_auto_activates_daemon_and_watches_project() {
    let env = TestEnv::new();
    std::fs::write(
        env.data_dir.join("config.json"),
        r#"{"quiet_period_ms":150,"max_wait_ms":600}"#,
    )
    .unwrap();
    env.write("src/main.rs", "fn main() {}\n");

    let mut mcp = env.spawn_mcp_with_auto();
    mcp.initialize();

    // Connecting alone must start the daemon in the background and watch the
    // MCP project working directory without any Snapback tool call.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut watched = false;
    while Instant::now() < deadline {
        if let Some(status) = env.try_cli_json(&["status", "--json"]) {
            if let Some(projects) = status["projects"].as_array() {
                watched = projects.iter().any(|project| {
                    let root = project["root_path"].as_str().unwrap_or("");
                    Path::new(root).file_name() == env.project.file_name()
                        && project["watched"] == true
                });
            }
        }
        if watched {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(watched, "project harus otomatis watched setelah MCP terhubung");

    // An edit made by the agent (without calling a Snapback tool) is captured.
    env.write("src/main.rs", "fn main() { println!(\"halo\"); }\n");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut recorded = false;
    while Instant::now() < deadline {
        if let Some(listed) = env.try_cli_json(&["list", "--json"]) {
            if let Some(snapshots) = listed.as_array() {
                recorded = snapshots.iter().any(|snapshot| {
                    snapshot["changes"]
                        .as_array()
                        .map(|changes| {
                            changes
                                .iter()
                                .any(|change| change["rel_path"] == "src/main.rs")
                        })
                        .unwrap_or(false)
                });
            }
        }
        if recorded {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    assert!(recorded, "perubahan pertama agent harus tercatat otomatis");

    mcp.close();
    env.stop_daemon();
}

fn same_root(root: &str, target: &Path) -> bool {
    fn norm(path: &Path) -> String {
        let text = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    }
    let target = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    norm(Path::new(root)) == norm(&target)
}

#[test]
fn diff_runs_and_status_tools_return_read_only_views() {
    let env = TestEnv::new();
    env.write("src/app.txt", "baris satu\nbaris dua\n");
    let mut mcp = env.spawn_mcp();
    mcp.initialize();

    let first = mcp.call_tool(
        "snapback_checkpoint",
        json!({ "project_path": env.project, "reason": "Awal" }),
    );
    let first_id = first["structuredContent"]["id"].as_i64().unwrap();
    env.write("src/app.txt", "baris satu\nbaris dua diubah\nbaris tiga\n");
    let second = mcp.call_tool(
        "snapback_checkpoint",
        json!({ "project_path": env.project, "reason": "Ubah app" }),
    );
    let second_id = second["structuredContent"]["id"].as_i64().unwrap();

    // snapback_diff shows the file list and line diff relative to the previous snapshot.
    let diff = mcp.call_tool(
        "snapback_diff",
        json!({ "project_path": env.project, "snapshot_id": second_id }),
    );
    assert_eq!(diff["isError"], false);
    assert_eq!(diff["structuredContent"]["snapshot_id"], json!(second_id));
    assert_eq!(diff["structuredContent"]["previous_snapshot_id"], json!(first_id));
    let files = diff["structuredContent"]["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f["rel_path"] == "src/app.txt"));
    let diff_text = diff["content"][0]["text"].as_str().unwrap();
    assert!(diff_text.contains("src/app.txt"), "diff tanpa file: {diff_text}");
    assert!(diff_text.contains("baris dua diubah"), "diff tanpa isi: {diff_text}");

    // Output is capped and says so when truncated.
    let capped = mcp.call_tool(
        "snapback_diff",
        json!({ "project_path": env.project, "snapshot_id": second_id, "max_lines": 1 }),
    );
    let capped_files = capped["structuredContent"]["files"].as_array().unwrap();
    assert_eq!(capped_files[0]["diff_truncated"], true);
    assert!(capped["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("dipotong"));

    // snapback_runs lists the run with touched files and enough detail for confirmation.
    let run = mcp.call_tool(
        "snapback_begin_run",
        json!({
            "project_path": env.project,
            "actor": "opencode/test",
            "task_summary": "Ubah README"
        }),
    );
    let run_id = run["structuredContent"]["id"].as_str().unwrap().to_string();
    env.write("README.md", "dokumentasi baru\n");
    let ended = mcp.call_tool("snapback_end_run", json!({ "run_id": run_id }));
    assert_eq!(ended["isError"], false);

    let runs = mcp.call_tool("snapback_runs", json!({ "project_path": env.project }));
    assert_eq!(runs["isError"], false);
    let run_entries = runs["structuredContent"]["runs"].as_array().unwrap();
    let listed = run_entries
        .iter()
        .find(|r| r["id"] == run_id.as_str())
        .expect("run ada di daftar");
    assert_eq!(listed["actor"], "opencode/test");
    assert_eq!(listed["active"], false);
    assert!(listed["touched_files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["rel_path"] == "README.md"));
    let runs_text = runs["content"][0]["text"].as_str().unwrap();
    assert!(runs_text.contains(&run_id));
    assert!(runs_text.contains("README.md"));
    assert!(runs_text.contains("termasuk editan manual"));

    // snapback_status reports registration, watcher state, snapshots and Git state.
    let status = mcp.call_tool("snapback_status", json!({ "project_path": env.project }));
    assert_eq!(status["isError"], false);
    let data = &status["structuredContent"];
    assert_eq!(data["registered"], true);
    assert_eq!(data["snapshot_count"].as_u64().unwrap() >= 2, true);
    assert_eq!(data["git"]["is_repo"], false);
    let status_text = status["content"][0]["text"].as_str().unwrap();
    assert!(status_text.contains("Terdaftar di Snapback: ya"));
    assert!(status_text.contains("bukan repositori Git"));

    mcp.close();
    env.stop_daemon();
}

#[test]
fn read_only_tools_do_not_register_or_watch_project() {
    let env = TestEnv::new();
    let neutral = TempDir::new().unwrap();
    let neutral_str = neutral.path().to_string_lossy().to_string();
    let mut mcp = env.spawn_mcp_with_env(&[
        ("SNAPBACK_MCP_AUTO_ACTIVATE", "1"),
        ("SNAPBACK_PROJECT_PATH", neutral_str.as_str()),
    ]);
    mcp.initialize();

    // Auto-watch is active for the neutral folder, proving auto-activation is on.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut neutral_watched = false;
    while Instant::now() < deadline {
        if let Some(status) = env.try_cli_json(&["status", "--json"]) {
            if let Some(projects) = status["projects"].as_array() {
                neutral_watched = projects.iter().any(|p| {
                    p["root_path"]
                        .as_str()
                        .map(|root| same_root(root, neutral.path()))
                        .unwrap_or(false)
                });
            }
        }
        if neutral_watched {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(neutral_watched, "auto-watch harus aktif untuk folder netral");

    // Read-only tools on another folder must not register or watch it.
    let status = mcp.call_tool("snapback_status", json!({ "project_path": env.project }));
    assert_eq!(status["isError"], false);
    assert_eq!(status["structuredContent"]["registered"], false);
    assert_eq!(status["structuredContent"]["watched"], false);
    assert!(status["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Terdaftar di Snapback: belum"));

    let list = mcp.call_tool_error("snapback_list", json!({ "project_path": env.project }));
    assert!(list.get("error").is_some(), "list harus error tanpa registrasi: {list}");
    let runs = mcp.call_tool_error("snapback_runs", json!({ "project_path": env.project }));
    assert!(runs.get("error").is_some(), "runs harus error tanpa registrasi: {runs}");
    let diff = mcp.call_tool_error(
        "snapback_diff",
        json!({ "project_path": env.project, "snapshot_id": 1 }),
    );
    assert!(diff.get("error").is_some(), "diff harus error tanpa registrasi: {diff}");

    let status = env.try_cli_json(&["status", "--json"]).expect("status json");
    let projects = status["projects"].as_array().unwrap();
    assert!(
        !projects.iter().any(|p| {
            p["root_path"]
                .as_str()
                .map(|root| same_root(root, &env.project))
                .unwrap_or(false)
        }),
        "tool read-only mendaftarkan proyek: {projects:?}"
    );

    mcp.close();
    env.stop_daemon();
}

#[test]
fn mcp_auto_run_is_opt_in_and_reaps_stale_auto_runs() {
    let env = TestEnv::new();
    env.write("main.rs", "fn main() {}\n");

    // Default: auto-run is OFF, so merely connecting does not open a run.
    let mut mcp = env.spawn_mcp();
    mcp.initialize();
    let err = mcp.call_tool_error("snapback_runs", json!({ "project_path": env.project }));
    assert!(
        err.get("error").is_some(),
        "auto-run default harus mati (proyek belum terdaftar): {err}"
    );
    mcp.close();
    env.stop_daemon();

    let auto_env = [
        ("SNAPBACK_MCP_AUTO_ACTIVATE", "0"),
        ("SNAPBACK_MCP_AUTO_RUN", "1"),
    ];

    // Opt-in: initialize opens one auto-run; EOF closes it and captures edits.
    let mut mcp = env.spawn_mcp_with_env(&auto_env);
    let init = mcp.initialize();
    assert!(init["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("Auto-run MCP AKTIF"));
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let auto_run = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["active"] == true && r["actor"] == "mcp:snapback-test")
        .expect("auto-run aktif setelah initialize")
        .clone();
    let auto_id = auto_run["id"].as_str().unwrap().to_string();
    assert!(auto_run["task_summary"]
        .as_str()
        .unwrap()
        .starts_with("Sesi MCP otomatis"));

    env.write("auto.txt", "ditulis saat auto-run\n");
    mcp.close();

    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let ended = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == auto_id.as_str())
        .expect("run auto ada setelah EOF");
    assert_eq!(ended["active"], false, "auto-run harus ditutup saat EOF");
    assert!(ended["touched_files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["rel_path"] == "auto.txt"));

    // Process killed without EOF leaves the auto-run active; next auto-run startup closes it.
    let mut stale = env.spawn_mcp_with_env(&auto_env);
    stale.initialize();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let stale_id = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["active"] == true)
        .expect("auto-run aktif")["id"]
        .as_str()
        .unwrap()
        .to_string();
    stale.kill_hard();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    assert_eq!(
        runs.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == stale_id.as_str())
            .unwrap()["active"],
        true,
        "run yang ditinggal proses mati masih aktif"
    );

    let mut next = env.spawn_mcp_with_env(&auto_env);
    next.initialize();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let stale_after = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == stale_id.as_str())
        .unwrap();
    assert_eq!(
        stale_after["active"], false,
        "auto-run lama harus ditutup saat startup auto-run berikutnya"
    );
    let active_auto: Vec<&Value> = runs
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["active"] == true && r["task_summary"]
            .as_str()
            .map(|s| s.starts_with("Sesi MCP otomatis"))
            .unwrap_or(false))
        .collect();
    assert_eq!(active_auto.len(), 1, "hanya satu auto-run aktif: {active_auto:?}");
    let next_auto_id = active_auto[0]["id"].as_str().unwrap().to_string();
    assert_ne!(next_auto_id, stale_id);

    // Manual runs are never reaped by auto-run cleanup.
    let manual = next.call_tool(
        "snapback_begin_run",
        json!({
            "project_path": env.project,
            "actor": "manual-runner",
            "task_summary": "Tugas manual"
        }),
    );
    let manual_id = manual["structuredContent"]["id"].as_str().unwrap().to_string();
    next.close();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    assert_eq!(
        runs.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == manual_id.as_str())
            .unwrap()["active"],
        true,
        "run manual tidak ikut ditutup saat auto-run ditutup"
    );

    let mut third = env.spawn_mcp_with_env(&auto_env);
    third.initialize();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    assert_eq!(
        runs.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == manual_id.as_str())
            .unwrap()["active"],
        true,
        "pembersihan auto-run tidak boleh menutup run manual"
    );
    third.close();
    env.stop_daemon();
}

#[test]
fn mcp_auto_run_keeps_runs_from_other_live_connections_active() {
    let env = TestEnv::new();
    env.write("main.rs", "fn main() {}\n");
    let auto_env = [
        ("SNAPBACK_MCP_AUTO_ACTIVATE", "0"),
        ("SNAPBACK_MCP_AUTO_RUN", "1"),
    ];

    let mut first = env.spawn_mcp_with_env(&auto_env);
    first.initialize();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let first_id = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["active"] == true && r["actor"] == "mcp:snapback-test")
        .expect("auto-run pertama aktif")
        ["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Second live connection on the same project must not reap the first
    // connection's auto-run.
    let mut second = env.spawn_mcp_with_env(&auto_env);
    second.initialize();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let first_after = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == first_id.as_str())
        .expect("auto-run pertama masih ada");
    assert_eq!(
        first_after["active"], true,
        "run koneksi MCP pertama harus tetap aktif saat koneksi kedua dimulai"
    );
    let active_auto: Vec<&Value> = runs
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| {
            r["active"] == true
                && r["task_summary"]
                    .as_str()
                    .map(|s| s.starts_with("Sesi MCP otomatis"))
                    .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        active_auto.len(),
        2,
        "dua koneksi hidup harus punya dua auto-run aktif: {active_auto:?}"
    );
    let second_id = active_auto
        .iter()
        .find(|r| r["id"] != first_id.as_str())
        .expect("auto-run koneksi kedua")
        ["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(second_id, first_id);

    // Closing the second connection must close only its own auto-run.
    second.close();
    let runs = env.try_cli_json(&["runs", "--json"]).expect("runs json");
    let runs = runs.as_array().unwrap();
    assert_eq!(
        runs.iter()
            .find(|r| r["id"] == first_id.as_str())
            .unwrap()["active"],
        true,
        "menutup koneksi kedua tidak boleh menutup auto-run koneksi pertama"
    );
    assert_eq!(
        runs.iter()
            .find(|r| r["id"] == second_id.as_str())
            .unwrap()["active"],
        false,
        "auto-run koneksi kedua harus ditutup saat EOF"
    );

    first.close();
    env.stop_daemon();
}

#[cfg(unix)]
#[test]
fn mcp_server_keeps_stdout_clean_when_daemon_logs() {
    let env = TestEnv::new();
    let mut mcp = env.spawn_mcp();
    mcp.initialize();
    let cp = mcp.call_tool("snapback_checkpoint", json!({ "project_path": env.project }));
    assert_eq!(cp["isError"], false);
    // Every stdout line read so far parsed as JSON-RPC. Closing must be clean.
    mcp.close();
    env.stop_daemon();
}
