//! MCP (Model Context Protocol) server over stdio.
//!
//! Framing: one JSON-RPC 2.0 message per line. **Nothing** except JSON-RPC
//! payloads is ever written to stdout; all logs go to stderr. Every tool call
//! is forwarded to `snapbackd` over local IPC (this process never touches
//! SQLite directly).

use anyhow::Result;
use serde_json::{json, Map, Value};
use snapback_daemon::{request_auto, IpcError};
use snapback_protocol::{
    DaemonRequest, DaemonResponse, FileChangeKind, ProjectInfo, RestoreResult, RestoreScope,
    RunInfo, Snapshot, SnapshotDiff,
};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";
const AUTO_ACTIVATE_ENV: &str = "SNAPBACK_MCP_AUTO_ACTIVATE";
const AUTO_RUN_ENV: &str = "SNAPBACK_MCP_AUTO_RUN";
const AUTO_RUN_TASK_PREFIX: &str = "Sesi MCP otomatis";
const DEFAULT_DIFF_FILES: usize = 12;
const DEFAULT_DIFF_LINES: usize = 80;
const MAX_RUN_TOUCHED_FILES: usize = 30;

struct RpcError {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, format!("Invalid params: {}", message.into()))
    }

    fn method_not_found(method: &str) -> Self {
        Self::new(-32601, format!("Method not found: {method}"))
    }

    fn daemon(message: impl Into<String>) -> Self {
        Self::new(-32000, message)
    }

    fn to_json(&self) -> Value {
        let mut error = Map::new();
        error.insert("code".to_string(), json!(self.code));
        error.insert("message".to_string(), json!(self.message));
        if let Some(data) = &self.data {
            error.insert("data".to_string(), data.clone());
        }
        Value::Object(error)
    }
}

struct AutoRunLease {
    run_id: String,
    lock_path: PathBuf,
    file: Option<File>,
}

impl AutoRunLease {
    fn acquire(run_id: String) -> std::io::Result<Self> {
        let dir = auto_run_lock_dir();
        fs::create_dir_all(&dir)?;
        let lock_path = dir.join(format!("{run_id}.lock"));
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
                Ok(Self {
                    run_id,
                    lock_path,
                    file: Some(file),
                })
            }
            Err(TryLockError::WouldBlock) => Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "auto-run lock sudah dipegang proses lain",
            )),
            Err(TryLockError::Error(err)) => Err(err),
        }
    }
}

impl Drop for AutoRunLease {
    fn drop(&mut self) {
        // Close the handle first so Windows can remove the lock file.
        self.file.take();
        let _ = fs::remove_file(&self.lock_path);
    }
}

enum AutoRunOwnerState {
    Alive,
    Dead,
    Unknown,
}

struct McpServer {
    client_name: String,
    protocol_version: String,
    auto_run: Option<AutoRunLease>,
}

impl McpServer {
    fn new() -> Self {
        Self {
            client_name: String::new(),
            protocol_version: LATEST_PROTOCOL_VERSION.to_string(),
            auto_run: None,
        }
    }

    fn source(&self) -> String {
        source_for_client(&self.client_name)
    }

    fn finish_auto_run(&mut self) {
        let Some(lease) = self.auto_run.take() else {
            return;
        };
        let run_id = lease.run_id.clone();
        match daemon_call(DaemonRequest::EndRun {
            run_id: run_id.clone(),
        }) {
            Ok(DaemonResponse::Ok { .. }) => {
                tracing::info!(%run_id, "auto-run MCP ditutup saat koneksi berakhir");
            }
            Ok(DaemonResponse::Err { message }) => {
                tracing::warn!(%run_id, %message, "gagal menutup auto-run MCP");
            }
            Ok(_) => {
                tracing::warn!(%run_id, "respons tidak terduga saat menutup auto-run MCP");
            }
            Err(err) => {
                tracing::warn!(%run_id, message = %err.message, "gagal menutup auto-run MCP");
            }
        }
        drop(lease);
    }

    /// Process one NDJSON line. Returns the response line (if any).
    fn handle_line(&mut self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(err) => {
                return Some(error_response(
                    Value::Null,
                    RpcError::new(-32700, format!("Parse error: {err}")),
                ));
            }
        };
        let Some(object) = message.as_object() else {
            return Some(error_response(
                Value::Null,
                RpcError::new(-32600, "Invalid Request: pesan harus berupa objek JSON"),
            ));
        };

        let id = object.get("id").cloned();
        let is_notification = id.is_none();
        let method = object.get("method").and_then(|m| m.as_str()).unwrap_or("");
        if method.is_empty() {
            if is_notification {
                return None;
            }
            return Some(error_response(
                id.unwrap_or(Value::Null),
                RpcError::new(-32600, "Invalid Request: field 'method' wajib ada"),
            ));
        }
        let params = object.get("params").cloned().unwrap_or(Value::Null);

        if is_notification {
            // Notifications never receive a response. `notifications/initialized`
            // and others need no side effects here.
            tracing::debug!(method, "notifikasi MCP diterima");
            return None;
        }
        let id = id.unwrap_or(Value::Null);

        match self.dispatch(method, &params) {
            Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
            Err(err) => Some(error_response(id, err)),
        }
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "initialize" => Ok(self.initialize(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools_catalog() })),
            "tools/call" => self.call_tool(params),
            "resources/list" => Ok(json!({ "resources": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            "logging/setLevel" => Ok(json!({})),
            other => Err(RpcError::method_not_found(other)),
        }
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let client_name = params
            .get("clientInfo")
            .and_then(|c| c.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("");
        if !client_name.is_empty() {
            self.client_name = client_name.to_string();
        }
        let requested = params
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or(LATEST_PROTOCOL_VERSION);
        self.protocol_version = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
            requested.to_string()
        } else {
            LATEST_PROTOCOL_VERSION.to_string()
        };
        tracing::info!(client = %self.client_name, protocol = %self.protocol_version, "MCP initialize");

        if self.auto_run.is_none() {
            self.auto_run = start_auto_run(&self.client_name);
        }
        let mut instructions = String::from(
            "Snapback adalah mesin waktu lokal untuk proyek kode. Saat MCP terhubung, Snapback otomatis menjalankan daemon di latar dan memantau proyek (kecuali dinonaktifkan lewat SNAPBACK_MCP_AUTO_ACTIVATE=0).\n\nDisiplin run (penting): panggil snapback_begin_run sebelum mulai mengubah file untuk SETIAP tugas, dan snapback_end_run segera setelah tugas itu selesai — bukan sekali per koneksi. Satu run untuk satu tugas agar undo_run tetap selektif. Simpan run_id; jika hilang setelah chat baru atau konteks penuh, panggil snapback_runs untuk menemukan sesi lewat actor, waktu, dan tugas.\n\nundo_run membatalkan SEMUA perubahan file sejak snapshot awal run sampai akhir run, termasuk editan manual user yang terjadi di rentang waktu itu — bukan hanya perubahan AI. Sebelum memanggil snapback_restore, tampilkan daftar file yang akan dipulihkan/dihapus (lihat snapback_runs atau snapback_diff) dan minta konfirmasi user. Gunakan snapback_diff untuk melihat isi perubahan sebuah snapshot, snapback_status untuk memeriksa apakah proyek terdaftar/di-watch, branch Git, dan run aktif. Tool baca (snapback_list, snapback_runs, snapback_diff, snapback_status) bersifat read-only dan tidak mendaftarkan atau memantau proyek; snapback_restore bersifat destruktif dan wajib dikonfirmasi.\n\nSaat restore berhasil, konteks file di disk berubah: hasil tool berisi daftar file yang berubah dan pesan untuk disinkronkan ke konteks AI.",
        );
        if let Some(lease) = &self.auto_run {
            let run_id = &lease.run_id;
            instructions.push_str(&format!(
                "\n\nAuto-run MCP AKTIF untuk koneksi ini (run_id={run_id}; diaktifkan lewat SNAPBACK_MCP_AUTO_RUN). Run ini sudah mencakup seluruh perubahan selama koneksi, termasuk editan manual, dan ditutup otomatis saat koneksi berakhir. Jangan memanggil snapback_begin_run/snapback_end_run untuk tugas biasa saat auto-run aktif; auto-run cocok untuk client yang membuka satu proses MCP per sesi."
            ));
        }
        json!({
            "protocolVersion": self.protocol_version,
            "capabilities": {
                "tools": { "listChanged": false }
            },
            "serverInfo": {
                "name": "snapback",
                "title": "Snapback Time Machine",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": instructions
        })
    }

    fn call_tool(&self, params: &Value) -> Result<Value, RpcError> {
        let name = params
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| RpcError::invalid_params("field 'name' wajib berupa string"))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !args.is_object() && !args.is_null() {
            return Err(RpcError::invalid_params("'arguments' harus berupa object"));
        }
        let args = args.as_object().cloned().unwrap_or_default();

        match name {
            "snapback_checkpoint" => self.tool_checkpoint(&args),
            "snapback_begin_run" => self.tool_begin_run(&args),
            "snapback_end_run" => self.tool_end_run(&args),
            "snapback_list" => self.tool_list(&args),
            "snapback_runs" => self.tool_runs(&args),
            "snapback_diff" => self.tool_diff(&args),
            "snapback_status" => self.tool_status(&args),
            "snapback_restore" => self.tool_restore(&args),
            other => Err(RpcError::invalid_params(format!("tool tidak dikenal: {other}"))),
        }
    }

    fn tool_checkpoint(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        ensure_watched(&project);
        let reason = optional_string(args, "reason")?;
        let label = reason
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty());

        let snapshot: Snapshot = expect_ok(daemon_call(DaemonRequest::CreateCheckpoint {
            root_path: project,
            source: self.source(),
            label: label.clone(),
            run_id: None,
        })?)?;

        let mut text = format!(
            "Checkpoint #{} tersimpan pada {}.\nRingkasan: {}\nFile dilacak: {}, file berubah: {}",
            snapshot.id,
            format_time_local(snapshot.created_at),
            snapshot.summary,
            snapshot.files.len(),
            snapshot.changed_count
        );
        if let Some(label) = &snapshot.label {
            text.push_str(&format!("\nAlasan/label: {label}"));
        }
        if !snapshot.changes.is_empty() {
            text.push_str("\nPerubahan:");
            for change in snapshot.changes.iter().take(30) {
                text.push_str(&format!(
                    "\n  {} {}",
                    marker(change.kind),
                    change.rel_path
                ));
            }
            if snapshot.changes.len() > 30 {
                text.push_str(&format!("\n  … dan {} file lainnya", snapshot.changes.len() - 30));
            }
        }
        Ok(tool_result(text, Some(json!(snapshot)), false))
    }

    fn tool_begin_run(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        ensure_watched(&project);
        let actor = optional_string(args, "actor")?
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| self.source());
        let task_summary = optional_string(args, "task_summary")?;
        let parent_run_id = optional_string(args, "parent_run_id")?.filter(|p| !p.trim().is_empty());

        let run: RunInfo = expect_ok(daemon_call(DaemonRequest::BeginRun {
            root_path: project,
            parent_run_id: parent_run_id.clone(),
            actor: actor.clone(),
            task_summary: task_summary.clone(),
        })?)?;

        let text = format!(
            "Sesi '{actor}' dimulai. run_id = {}\nParent run: {}\nTugas: {}\nGunakan run_id ini untuk snapback_end_run saat selesai, atau sebagai scope.undo_run.run_id pada snapback_restore untuk membatalkan perubahan sesi ini saja.",
            run.id,
            parent_run_id.as_deref().unwrap_or("-"),
            task_summary.as_deref().unwrap_or("-")
        );
        Ok(tool_result(text, Some(json!(run)), false))
    }

    fn tool_end_run(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let run_id = required_string(args, "run_id")?;
        let run: RunInfo = expect_ok(daemon_call(DaemonRequest::EndRun { run_id })?)?;
        let mut text = format!(
            "Sesi '{}' selesai. {} file tersentuh selama sesi ini.",
            run.actor,
            run.touched_files.len()
        );
        for change in &run.touched_files {
            text.push_str(&format!("\n  {} {}", marker(change.kind), change.rel_path));
        }
        Ok(tool_result(text, Some(json!(run)), false))
    }

    fn tool_list(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        let limit = optional_u64(args, "limit")?.unwrap_or(20).clamp(1, 200);
        let snapshots: Vec<Snapshot> = expect_ok(daemon_call(DaemonRequest::ListSnapshots {
            root_path: project,
            limit: limit as usize,
        })?)?;

        let text = if snapshots.is_empty() {
            "Belum ada snapshot untuk proyek ini.".to_string()
        } else {
            let mut lines = Vec::new();
            for snapshot in &snapshots {
                let label = snapshot
                    .label
                    .as_deref()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| format!(" [\"{l}\"]"))
                    .unwrap_or_default();
                let safety = if snapshot.is_safety_backup { " [safety]" } else { "" };
                let pinned = if snapshot.pinned { " [disimpan]" } else { "" };
                lines.push(format!(
                    "#{} | {} | {} |{}{} {} | {} perubahan | {}",
                    snapshot.id,
                    format_time_local(snapshot.created_at),
                    snapshot.source,
                    safety,
                    pinned,
                    label,
                    snapshot.changed_count,
                    snapshot.summary
                ));
            }
            lines.join("\n")
        };
        Ok(tool_result(text, Some(json!({ "snapshots": snapshots })), false))
    }

    fn tool_runs(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        let limit = optional_u64(args, "limit")?.unwrap_or(20).clamp(1, 100) as usize;
        let runs: Vec<RunInfo> = expect_ok(daemon_call(DaemonRequest::ListRuns {
            root_path: project,
            limit,
        })?)?;

        let text = if runs.is_empty() {
            "Belum ada sesi agent yang tercatat untuk proyek ini.".to_string()
        } else {
            let mut out = format!("Daftar {} sesi terbaru (baru dulu):", runs.len());
            for run in &runs {
                out.push_str(&format!(
                    "\n\n[{}] {} | {} | run_id={}",
                    if run.active { "AKTIF" } else { "selesai" },
                    format_time_local(run.started_at),
                    run.actor,
                    run.id
                ));
                if let Some(task) = run
                    .task_summary
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                {
                    out.push_str(&format!("\n  Tugas: {task}"));
                }
                if let Some(parent) = run.parent_run_id.as_deref() {
                    out.push_str(&format!("\n  Run induk: {parent}"));
                }
                let total = run.touched_files.len();
                if total == 0 {
                    out.push_str("\n  File tersentuh: belum ada");
                } else {
                    out.push_str(&format!("\n  File tersentuh ({total}):"));
                    for change in run.touched_files.iter().take(MAX_RUN_TOUCHED_FILES) {
                        out.push_str(&format!(
                            "\n    {} {}",
                            marker(change.kind),
                            change.rel_path
                        ));
                    }
                    if total > MAX_RUN_TOUCHED_FILES {
                        out.push_str(&format!(
                            "\n    … dan {} file lainnya",
                            total - MAX_RUN_TOUCHED_FILES
                        ));
                    }
                }
                if run.active {
                    out.push_str(
                        "\n  Catatan: run masih aktif; undo_run mencakup perubahan hingga snapshot terakhir, termasuk editan manual.",
                    );
                }
            }
            out.push_str("\n\nSebelum snapback_restore, tampilkan daftar file yang akan dipulihkan/dihapus dan minta konfirmasi user. undo_run mencakup semua perubahan selama run, termasuk editan manual.");
            out
        };

        let run_values: Vec<Value> = runs
            .iter()
            .map(|run| {
                let total = run.touched_files.len();
                let mut value = serde_json::to_value(run).unwrap_or_else(|_| json!({}));
                if let Some(object) = value.as_object_mut() {
                    object.insert("touched_file_count".to_string(), json!(total));
                    object.insert(
                        "touched_files_truncated".to_string(),
                        json!(total > MAX_RUN_TOUCHED_FILES),
                    );
                    let capped: Vec<_> = run
                        .touched_files
                        .iter()
                        .take(MAX_RUN_TOUCHED_FILES)
                        .cloned()
                        .collect();
                    object.insert(
                        "touched_files".to_string(),
                        serde_json::to_value(&capped).unwrap_or(Value::Null),
                    );
                }
                value
            })
            .collect();
        Ok(tool_result(
            text,
            Some(json!({
                "runs": run_values,
                "touched_files_limit": MAX_RUN_TOUCHED_FILES
            })),
            false,
        ))
    }

    fn tool_diff(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        let snapshot_id = optional_i64(args, "snapshot_id")?
            .ok_or_else(|| RpcError::invalid_params("'snapshot_id' wajib berupa integer"))?;
        let max_files = optional_u64(args, "max_files")?
            .unwrap_or(DEFAULT_DIFF_FILES as u64)
            .clamp(1, 50) as usize;
        let max_lines = optional_u64(args, "max_lines")?
            .unwrap_or(DEFAULT_DIFF_LINES as u64)
            .clamp(1, 400) as usize;

        let diff: SnapshotDiff = expect_ok(daemon_call(DaemonRequest::GetSnapshotDiff {
            root_path: project,
            snapshot_id,
        })?)?;
        let total_files = diff.files.len();
        let text = if total_files == 0 {
            format!("Snapshot #{} tidak mengubah file apa pun.", diff.snapshot_id)
        } else {
            let mut out = match diff.previous_snapshot_id {
                Some(previous) => format!(
                    "Diff snapshot #{} (dibanding #{previous}): {total_files} file berubah.",
                    diff.snapshot_id
                ),
                None => format!(
                    "Diff snapshot #{} (snapshot awal): {total_files} file berubah.",
                    diff.snapshot_id
                ),
            };
            for file in diff.files.iter().take(max_files) {
                out.push_str(&format!(
                    "\n\n{} {} ({})",
                    marker(file.change),
                    file.rel_path,
                    change_label(file.change)
                ));
                if file.is_binary {
                    out.push_str("\n  (file biner — diff baris tidak tersedia)");
                } else if file.diff.trim().is_empty() {
                    out.push_str("\n  (tidak ada perubahan baris)");
                } else {
                    let (shown, truncated) = truncate_diff_lines(&file.diff, max_lines);
                    out.push('\n');
                    out.push_str(&shown);
                    if truncated {
                        out.push_str(&format!(
                            "\n  … diff dipotong di {max_lines} baris (naikkan max_lines untuk melihat lebih banyak)"
                        ));
                    }
                }
            }
            if total_files > max_files {
                out.push_str(&format!(
                    "\n\n… dan {} file lainnya (naikkan max_files untuk melihat lebih banyak)",
                    total_files - max_files
                ));
            }
            out
        };

        let mut files_json = Vec::new();
        for file in diff.files.iter().take(max_files) {
            let (shown, truncated) = if file.is_binary {
                (file.diff.clone(), false)
            } else {
                truncate_diff_lines(&file.diff, max_lines)
            };
            files_json.push(json!({
                "rel_path": file.rel_path,
                "change": file.change,
                "is_binary": file.is_binary,
                "diff": shown,
                "diff_truncated": truncated,
                "old_size": file.old_size,
                "new_size": file.new_size,
            }));
        }
        Ok(tool_result(
            text,
            Some(json!({
                "snapshot_id": diff.snapshot_id,
                "previous_snapshot_id": diff.previous_snapshot_id,
                "total_files": total_files,
                "files": files_json,
                "omitted_files": total_files.saturating_sub(max_files),
                "max_files": max_files,
                "max_lines": max_lines
            })),
            false,
        ))
    }

    fn tool_status(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        let projects: Vec<ProjectInfo> =
            expect_ok(daemon_call(DaemonRequest::ListProjects {
                include_deleted: false,
            })?)?;
        let info = projects
            .into_iter()
            .find(|candidate| same_path(Path::new(&candidate.root_path), &project));

        let active_runs: Vec<RunInfo> = if info.is_some() {
            let runs: Vec<RunInfo> = expect_ok(daemon_call(DaemonRequest::ListRuns {
                root_path: project.clone(),
                limit: 30,
            })?)?;
            runs.into_iter().filter(|run| run.active).collect()
        } else {
            Vec::new()
        };
        let git = snapback_core::git::status(&project);

        let mut text = format!("Status proyek: {}", project.display());
        match &info {
            Some(project_info) => {
                text.push_str("\nTerdaftar di Snapback: ya");
                text.push_str(&format!(
                    "\nWatcher: {} (folder tersembunyi: {})",
                    if project_info.watched { "aktif" } else { "nonaktif" },
                    if project_info.watch_hidden { "ikut dipantau" } else { "tidak dipantau" }
                ));
                text.push_str(&format!(
                    "\nSnapshot: {} | Run aktif: {}",
                    project_info.snapshot_count,
                    project_info.active_runs.max(active_runs.len() as u64)
                ));
                text.push_str(&format!(
                    "\nRingkasan snapshot terakhir: {}",
                    project_info
                        .latest_summary
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("-")
                ));
                if let Some(agent) = project_info
                    .active_agent
                    .as_deref()
                    .filter(|a| !a.trim().is_empty())
                {
                    text.push_str(&format!("\nAgent aktif: {agent}"));
                }
            }
            None => {
                text.push_str("\nTerdaftar di Snapback: belum");
                text.push_str(
                    "\nWatcher: nonaktif — proyek belum terdaftar; panggil snapback_checkpoint atau snapback_begin_run untuk mulai merekam (atau aktifkan auto-watch).",
                );
                text.push_str("\nSnapshot: 0 | Run aktif: 0");
                text.push_str("\nRingkasan snapshot terakhir: -");
            }
        }
        if active_runs.is_empty() {
            text.push_str("\nRun aktif: tidak ada");
        } else {
            text.push_str(&format!("\nRun aktif ({}):", active_runs.len()));
            for run in &active_runs {
                text.push_str(&format!(
                    "\n  - {} | {} | {} | {} file tersentuh",
                    run.id,
                    run.actor,
                    run.task_summary
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .unwrap_or("-"),
                    run.touched_files.len()
                ));
            }
        }
        if git.is_repo {
            let head = git
                .head
                .as_deref()
                .map(|h| if h.len() > 7 { &h[..7] } else { h })
                .unwrap_or("-");
            let branch = if git.detached {
                format!("detached HEAD {head}")
            } else {
                git.current_branch
                    .clone()
                    .unwrap_or_else(|| "HEAD".to_string())
            };
            text.push_str(&format!(
                "\nGit: branch {branch} | {} | HEAD {head}",
                if git.dirty {
                    "ada perubahan belum di-commit"
                } else {
                    "bersih"
                }
            ));
        } else {
            text.push_str("\nGit: bukan repositori Git (atau git tidak tersedia)");
        }

        let active_run_values: Vec<Value> = active_runs
            .iter()
            .map(|run| {
                json!({
                    "id": run.id,
                    "actor": run.actor,
                    "task_summary": run.task_summary,
                    "parent_run_id": run.parent_run_id,
                    "started_at": run.started_at,
                    "active": run.active,
                    "touched_file_count": run.touched_files.len()
                })
            })
            .collect();
        let structured = json!({
            "project_path": project.to_string_lossy(),
            "registered": info.is_some(),
            "watched": info.as_ref().map(|p| p.watched).unwrap_or(false),
            "watch_hidden": info.as_ref().map(|p| p.watch_hidden).unwrap_or(false),
            "snapshot_count": info.as_ref().map(|p| p.snapshot_count).unwrap_or(0),
            "active_run_count": info.as_ref().map(|p| p.active_runs).unwrap_or(0),
            "active_runs": active_run_values,
            "latest_summary": info.as_ref().and_then(|p| p.latest_summary.clone()),
            "project": info,
            "git": {
                "is_repo": git.is_repo,
                "repo_root": git.repo_root,
                "can_manage": git.can_manage,
                "current_branch": git.current_branch,
                "head": git.head,
                "detached": git.detached,
                "dirty": git.dirty,
                "branch_count": git.branches.len()
            }
        });
        Ok(tool_result(text, Some(structured), false))
    }

    fn tool_restore(&self, args: &Map<String, Value>) -> Result<Value, RpcError> {
        let project = required_project_path(args, "project_path")?;
        ensure_watched(&project);
        let scope = match args.get("scope") {
            None | Some(Value::Null) => RestoreScope::FullProject,
            Some(Value::String(s)) if s == "full_project" || s == "full" => RestoreScope::FullProject,
            Some(value) => serde_json::from_value::<RestoreScope>(value.clone()).map_err(|err| {
                RpcError::invalid_params(format!(
                    "'scope' tidak valid ({err}); contoh: {{\"type\":\"full_project\"}}, {{\"type\":\"only_files\",\"rel_paths\":[\"src/a.ts\"]}}, atau {{\"type\":\"undo_run\",\"run_id\":\"...\"}}"
                ))
            })?,
        };
        let filter_rel_paths = optional_path_list(args, "files")?;
        let target_snapshot_id = match (&scope, args.get("snapshot_id")) {
            (RestoreScope::UndoRun { .. }, _) => optional_i64(args, "snapshot_id")?.unwrap_or(0),
            (_, Some(value)) => value.as_i64().ok_or_else(|| {
                RpcError::invalid_params("'snapshot_id' wajib berupa integer")
            })?,
            (_, None) => {
                return Err(RpcError::invalid_params(
                    "'snapshot_id' wajib diisi kecuali memakai scope undo_run",
                ))
            }
        };
        let force = optional_bool(args, "force_overwrite_conflicts")?.unwrap_or(false);
        let ignore_active = optional_bool(args, "ignore_active_edits")?.unwrap_or(false);
        let switch_branch = optional_bool(args, "switch_branch")?.unwrap_or(false);
        let ignore_branch_mismatch =
            optional_bool(args, "ignore_branch_mismatch")?.unwrap_or(false);

        let response = daemon_call(DaemonRequest::Restore {
            root_path: project,
            target_snapshot_id,
            scope,
            force_overwrite_conflicts: force,
            ignore_active_edits: ignore_active,
            filter_rel_paths,
            switch_branch,
            ignore_branch_mismatch,
        })?;

        match response {
            DaemonResponse::Ok { data } => {
                let result: RestoreResult = serde_json::from_value(data.clone())
                    .map_err(|err| RpcError::daemon(format!("respons restore tidak dikenali: {err}")))?;
                let mut text = String::new();
                text.push_str(&result.message_for_ai);
                text.push_str("\n\nRingkasan: ");
                text.push_str(&result.summary);
                if !result.restored_files.is_empty() {
                    text.push_str(&format!("\nFile dipulihkan: {}", result.restored_files.join(", ")));
                }
                if !result.deleted_files.is_empty() {
                    text.push_str(&format!("\nFile dihapus: {}", result.deleted_files.join(", ")));
                }
                if !result.skipped_files.is_empty() {
                    text.push_str(&format!("\nFile dilewati: {}", result.skipped_files.join(", ")));
                }
                if let Some(safety) = result.safety_backup_id {
                    text.push_str(&format!("\nSafety backup: #{safety}"));
                }
                Ok(tool_result(text, Some(data), false))
            }
            DaemonResponse::Conflict { conflicts } => {
                let mut text = String::from(
                    "Restore dibatalkan karena konflik: file berikut sudah berubah lagi setelah titik/sesi tersebut, jadi menimpa begitu saja berisiko menghapus perubahan lain.\n",
                );
                for conflict in &conflicts {
                    text.push_str(&format!(
                        "- {} (sekarang: {}, diharapkan: {}) — {}\n",
                        conflict.rel_path,
                        short_hash(&conflict.current_hash),
                        short_hash(&conflict.expected_hash),
                        conflict.reason
                    ));
                }
                text.push_str("Jika user memang ingin menimpa perubahan tersebut, panggil snapback_restore lagi dengan force_overwrite_conflicts=true. Untuk memilih sebagian file saja, pakai scope only_files.");
                Ok(tool_result(
                    text,
                    Some(json!({ "status": "conflict", "conflicts": conflicts })),
                    true,
                ))
            }
            DaemonResponse::ActiveEditWarning { last_activity_ms } => {
                let text = format!(
                    "Agent atau proses lain tampaknya masih menulis file (aktivitas terakhir {} ms lalu). Tunggu beberapa detik agar tulisan selesai, lalu panggil snapback_restore lagi; atau panggil dengan ignore_active_edits=true bila yakin aman.",
                    last_activity_ms
                );
                Ok(tool_result(
                    text,
                    Some(json!({
                        "status": "active_edit_warning",
                        "last_activity_ms": last_activity_ms
                    })),
                    true,
                ))
            }
            DaemonResponse::BranchMismatch {
                current_branch,
                snapshot_branch,
                can_switch,
                message,
            } => {
                let mut text = format!("Peringatan branch: {message}\nRestore belum dilakukan.");
                text.push_str(
                    "\nPilih: panggil ulang dengan ignore_branch_mismatch=true untuk restore file saja",
                );
                if can_switch {
                    text.push_str(", atau switch_branch=true untuk pindah ke branch snapshot lalu restore.");
                } else {
                    text.push('.');
                }
                Ok(tool_result(
                    text,
                    Some(json!({
                        "status": "branch_mismatch",
                        "current_branch": current_branch,
                        "snapshot_branch": snapshot_branch,
                        "can_switch": can_switch
                    })),
                    true,
                ))
            }
            DaemonResponse::Err { message } => Err(RpcError::daemon(message)),
        }
    }
}

fn daemon_call(request: DaemonRequest) -> Result<DaemonResponse, RpcError> {
    request_auto(&request).map_err(|err| match err {
        IpcError::Unavailable(detail) | IpcError::StartFailed(detail) => RpcError::new(
            -32001,
            format!("snapbackd tidak dapat dihubungi: {detail}"),
        ),
        IpcError::Timeout => RpcError::new(-32001, "snapbackd tidak dapat dihubungi: timeout"),
        other => RpcError::new(-32001, format!("snapbackd tidak dapat dihubungi: {other}")),
    })
}

fn expect_ok<T: serde::de::DeserializeOwned>(response: DaemonResponse) -> Result<T, RpcError> {
    match response {
        DaemonResponse::Ok { data } => serde_json::from_value(data)
            .map_err(|err| RpcError::daemon(format!("respons daemon tidak dikenali: {err}"))),
        DaemonResponse::Err { message } => Err(RpcError::daemon(message)),
        DaemonResponse::Conflict { conflicts } => Err(RpcError::daemon(format!(
            "konflik tidak terduga dari daemon: {} file",
            conflicts.len()
        ))),
        DaemonResponse::ActiveEditWarning { last_activity_ms } => Err(RpcError::daemon(format!(
            "peringatan edit aktif tidak terduga dari daemon ({last_activity_ms} ms)"
        ))),
        DaemonResponse::BranchMismatch { message, .. } => Err(RpcError::daemon(format!(
            "peringatan branch tidak terduga dari daemon: {message}"
        ))),
    }
}

fn error_response(id: Value, error: RpcError) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": error.to_json() })
}

fn tool_result(text: impl Into<String>, structured: Option<Value>, is_error: bool) -> Value {
    let mut result = Map::new();
    result.insert(
        "content".to_string(),
        json!([{ "type": "text", "text": text.into() }]),
    );
    result.insert("isError".to_string(), json!(is_error));
    if let Some(structured) = structured {
        result.insert("structuredContent".to_string(), structured);
    }
    Value::Object(result)
}

// ---------------------------------------------------------------------- argument helpers

fn optional_string(args: &Map<String, Value>, key: &str) -> Result<Option<String>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(RpcError::invalid_params(format!(
            "'{key}' harus berupa string"
        ))),
    }
}

fn required_string(args: &Map<String, Value>, key: &str) -> Result<String, RpcError> {
    match optional_string(args, key)? {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(RpcError::invalid_params(format!(
            "'{key}' wajib diisi dan tidak boleh kosong"
        ))),
    }
}

fn optional_u64(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            RpcError::invalid_params(format!("'{key}' harus berupa integer >= 0"))
        }),
    }
}

fn optional_i64(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(|| {
            RpcError::invalid_params(format!("'{key}' harus berupa integer"))
        }),
    }
}

fn optional_bool(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(RpcError::invalid_params(format!(
            "'{key}' harus berupa boolean"
        ))),
    }
}

fn optional_path_list(args: &Map<String, Value>, key: &str) -> Result<Option<Vec<PathBuf>>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item.as_str() {
                    Some(text) if !text.trim().is_empty() => out.push(PathBuf::from(text)),
                    _ => {
                        return Err(RpcError::invalid_params(format!(
                            "setiap item '{key}' harus berupa path string yang tidak kosong"
                        )))
                    }
                }
            }
            if out.is_empty() {
                Ok(None)
            } else {
                Ok(Some(out))
            }
        }
        Some(_) => Err(RpcError::invalid_params(format!(
            "'{key}' harus berupa array path relatif proyek"
        ))),
    }
}

fn required_project_path(args: &Map<String, Value>, key: &str) -> Result<PathBuf, RpcError> {
    let raw = required_string(args, key)?;
    validate_project_path(&raw).map_err(RpcError::invalid_params)
}

/// Validate that `project_path` points at an existing directory.
pub fn validate_project_path(raw: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw);
    if !path.exists() {
        return Err(format!(
            "project_path tidak ditemukan: {}",
            path.display()
        ));
    }
    if !path.is_dir() {
        return Err(format!(
            "project_path bukan folder: {}",
            path.display()
        ));
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|err| format!("project_path tidak dapat diakses ({}): {err}", path.display()))?;
    Ok(canonical)
}

fn auto_activate_enabled() -> bool {
    match std::env::var(AUTO_ACTIVATE_ENV) {
        Ok(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            !matches!(normalized.as_str(), "0" | "false" | "no" | "off")
        }
        Err(_) => true,
    }
}

fn auto_run_enabled() -> bool {
    match std::env::var(AUTO_RUN_ENV) {
        Ok(raw) => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

fn source_for_client(client_name: &str) -> String {
    let client = sanitize_actor(client_name);
    if client.is_empty() {
        "mcp".to_string()
    } else {
        format!("mcp:{client}")
    }
}

fn is_auto_run(run: &RunInfo) -> bool {
    run.task_summary
        .as_deref()
        .map(|summary| summary.trim_start().starts_with(AUTO_RUN_TASK_PREFIX))
        .unwrap_or(false)
}

fn auto_run_lock_dir() -> PathBuf {
    snapback_core::resolve_data_dir()
        .join("run")
        .join("auto-runs")
}

fn auto_run_owner_state(run_id: &str) -> AutoRunOwnerState {
    let lock_path = auto_run_lock_dir().join(format!("{run_id}.lock"));
    let file = match OpenOptions::new().read(true).write(true).open(&lock_path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return AutoRunOwnerState::Dead;
        }
        Err(err) => {
            tracing::debug!(run_id, path = %lock_path.display(), %err, "gagal membuka lock auto-run");
            return AutoRunOwnerState::Unknown;
        }
    };
    match file.try_lock() {
        Ok(()) => {
            // The owner is gone and its OS lock was released. Close the handle
            // before removing the leftover file (required on Windows).
            drop(file);
            let _ = fs::remove_file(&lock_path);
            AutoRunOwnerState::Dead
        }
        Err(TryLockError::WouldBlock) => AutoRunOwnerState::Alive,
        Err(TryLockError::Error(err)) => {
            tracing::debug!(run_id, path = %lock_path.display(), %err, "gagal memeriksa lock auto-run");
            AutoRunOwnerState::Unknown
        }
    }
}

/// Close auto-runs left active by a previous MCP process that was killed
/// before it could call EndRun. Only runs tagged with the auto-run marker are
/// touched, manual runs are left alone, and runs whose owner still holds its
/// per-run lock (another live MCP connection) are preserved.
fn reap_stale_auto_runs(project: &Path) {
    let runs: Vec<RunInfo> = match daemon_call(DaemonRequest::ListRuns {
        root_path: project.to_path_buf(),
        limit: 200,
    }) {
        Ok(response) => match expect_ok(response) {
            Ok(runs) => runs,
            Err(err) => {
                tracing::debug!(message = %err.message, "gagal membaca run untuk pembersihan auto-run");
                return;
            }
        },
        Err(err) => {
            tracing::debug!(message = %err.message, "gagal menghubungi daemon untuk pembersihan auto-run");
            return;
        }
    };
    for run in runs.into_iter().filter(|run| run.active && is_auto_run(run)) {
        match auto_run_owner_state(&run.id) {
            AutoRunOwnerState::Alive => {
                tracing::debug!(
                    run_id = %run.id,
                    "auto-run MCP dimiliki proses lain yang masih hidup; tidak ditutup"
                );
                continue;
            }
            AutoRunOwnerState::Unknown => {
                tracing::debug!(
                    run_id = %run.id,
                    "status pemilik auto-run tidak diketahui; tidak ditutup"
                );
                continue;
            }
            AutoRunOwnerState::Dead => {}
        }
        match daemon_call(DaemonRequest::EndRun {
            run_id: run.id.clone(),
        }) {
            Ok(DaemonResponse::Ok { .. }) => {
                tracing::info!(run_id = %run.id, "auto-run MCP lama ditutup saat pembersihan");
            }
            Ok(DaemonResponse::Err { message }) => {
                tracing::debug!(run_id = %run.id, %message, "auto-run MCP lama gagal ditutup");
            }
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(
                    run_id = %run.id,
                    message = %err.message,
                    "auto-run MCP lama gagal ditutup"
                );
            }
        }
    }
}

/// Opt-in (`SNAPBACK_MCP_AUTO_RUN=1`): wrap the whole MCP connection in one
/// run so each client session can be undone as a unit, even if the agent
/// never calls snapback_begin_run. Default is off.
fn start_auto_run(client_name: &str) -> Option<AutoRunLease> {
    if !auto_run_enabled() {
        return None;
    }
    let candidate = env_path("SNAPBACK_PROJECT_PATH").or_else(|| std::env::current_dir().ok())?;
    let canonical = match validate_project_path(&candidate.to_string_lossy()) {
        Ok(path) => path,
        Err(err) => {
            tracing::debug!(path = %candidate.display(), %err, "project MCP tidak valid untuk auto-run");
            return None;
        }
    };
    if is_risky_project_root(&canonical) {
        tracing::debug!(path = %canonical.display(), "folder induk/sistem dilewati untuk auto-run");
        return None;
    }
    let _ = watch_project_best_effort(&canonical, "auto-run");
    reap_stale_auto_runs(&canonical);

    let client = client_name.trim();
    let task_summary = if client.is_empty() {
        AUTO_RUN_TASK_PREFIX.to_string()
    } else {
        format!("{AUTO_RUN_TASK_PREFIX} ({client})")
    };
    match daemon_call(DaemonRequest::BeginRun {
        root_path: canonical.clone(),
        parent_run_id: None,
        actor: source_for_client(client_name),
        task_summary: Some(task_summary),
    }) {
        Ok(DaemonResponse::Ok { data }) => match serde_json::from_value::<RunInfo>(data) {
            Ok(run) => match AutoRunLease::acquire(run.id.clone()) {
                Ok(lease) => {
                    tracing::info!(run_id = %run.id, path = %canonical.display(), "auto-run MCP dimulai");
                    Some(lease)
                }
                Err(err) => {
                    tracing::warn!(run_id = %run.id, %err, "gagal mengunci auto-run MCP");
                    let _ = daemon_call(DaemonRequest::EndRun {
                        run_id: run.id,
                    });
                    None
                }
            },
            Err(err) => {
                tracing::warn!(%err, "respons BeginRun auto-run tidak dikenali");
                None
            }
        },
        Ok(DaemonResponse::Err { message }) => {
            tracing::warn!(%message, "gagal memulai auto-run MCP");
            None
        }
        Ok(_) => None,
        Err(err) => {
            tracing::warn!(message = %err.message, "gagal memulai auto-run MCP");
            None
        }
    }
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

#[cfg(windows)]
fn comparable_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

#[cfg(not(windows))]
fn comparable_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn same_path(a: &Path, b: &Path) -> bool {
    comparable_path(a) == comparable_path(b)
}

fn same_or_under(path: &Path, base: &Path) -> bool {
    let p = comparable_path(path);
    let b = comparable_path(base);
    if p == b {
        return true;
    }
    let prefix = if b.ends_with(std::path::MAIN_SEPARATOR) {
        b
    } else {
        format!("{b}{}", std::path::MAIN_SEPARATOR)
    };
    p.starts_with(&prefix)
}

/// Avoid auto-registering a drive root, the user's home/Users folder, or
/// operating-system directories when the MCP client starts in a broad cwd.
pub(crate) fn is_risky_project_root(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let home = env_path("HOME").or_else(|| env_path("USERPROFILE"));
    if let Some(home) = &home {
        if same_path(path, home) {
            return true;
        }
        if home
            .parent()
            .map(|parent| !parent.as_os_str().is_empty() && same_path(path, parent))
            .unwrap_or(false)
        {
            return true;
        }
    }
    if cfg!(windows) {
        for key in ["SystemRoot", "windir", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
            if let Some(base) = env_path(key) {
                if same_or_under(path, &base) {
                    return true;
                }
            }
        }
        return false;
    }
    const EXACT: &[&str] = &[
        "/",
        "/tmp",
        "/var",
        "/private/tmp",
        "/private/var",
        "/home",
        "/Users",
        "/root",
        "/opt",
        "/mnt",
        "/media",
        "/srv",
        "/run",
    ];
    for base in EXACT {
        if same_path(path, Path::new(base)) {
            return true;
        }
    }
    const SYSTEM_TREES: &[&str] = &[
        "/bin",
        "/sbin",
        "/usr",
        "/etc",
        "/lib",
        "/lib64",
        "/boot",
        "/dev",
        "/proc",
        "/sys",
        "/System",
        "/Library",
        "/Applications",
    ];
    SYSTEM_TREES
        .iter()
        .any(|base| same_or_under(path, Path::new(base)))
}

fn watch_project_best_effort(project: &Path, context: &str) -> bool {
    match daemon_call(DaemonRequest::WatchProject {
        root_path: project.to_path_buf(),
    }) {
        Ok(DaemonResponse::Err { message }) => {
            tracing::warn!(%message, %context, "auto-watch project MCP gagal");
            false
        }
        Ok(_) => true,
        Err(err) => {
            tracing::debug!(message = %err.message, %context, "auto-watch project MCP gagal");
            false
        }
    }
}

/// Called before every tool that names a project so the first change made by
/// an AI agent is recorded even if the MCP startup thread lost the race.
fn ensure_watched(project: &Path) {
    if !auto_activate_enabled() || is_risky_project_root(project) {
        return;
    }
    let _ = watch_project_best_effort(project, "tool");
}

/// Non-blocking daemon warm-up when `snapback mcp` connects: start the daemon
/// and watch the project from `SNAPBACK_PROJECT_PATH` (or cwd) in the
/// background so the first agent edit is captured even when the agent never
/// calls a Snapback tool.
fn start_auto_watch() {
    if !auto_activate_enabled() {
        return;
    }
    let candidate = env_path("SNAPBACK_PROJECT_PATH").or_else(|| std::env::current_dir().ok());
    let Some(candidate) = candidate else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("snapback-mcp-autowatch".to_string())
        .spawn(move || {
            let Ok(canonical) = validate_project_path(&candidate.to_string_lossy()) else {
                tracing::debug!(path = %candidate.display(), "project MCP tidak valid untuk auto-watch");
                return;
            };
            if is_risky_project_root(&canonical) {
                tracing::debug!(path = %canonical.display(), "folder induk/sistem dilewati untuk auto-watch");
                return;
            }
            if watch_project_best_effort(&canonical, "startup") {
                tracing::info!(path = %canonical.display(), "Snapback auto-watch aktif untuk proyek MCP");
            }
        });
    if let Err(err) = spawned {
        tracing::warn!(%err, "gagal memulai thread auto-watch MCP");
    }
}

fn sanitize_actor(input: &str) -> String {
    let cleaned: String = input
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let collapsed = cleaned.trim_matches('-').to_string();
    if collapsed.len() > 48 {
        collapsed[..48].to_string()
    } else {
        collapsed
    }
}

fn format_time_local(ts_ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| format!("ts={ts_ms}"))
}

fn marker(kind: FileChangeKind) -> &'static str {
    match kind {
        FileChangeKind::Added => "+",
        FileChangeKind::Modified => "~",
        FileChangeKind::Deleted => "-",
    }
}

fn change_label(kind: FileChangeKind) -> &'static str {
    match kind {
        FileChangeKind::Added => "Baru",
        FileChangeKind::Modified => "Diubah",
        FileChangeKind::Deleted => "Dihapus",
    }
}

fn truncate_diff_lines(diff: &str, max_lines: usize) -> (String, bool) {
    let lines: Vec<&str> = diff.lines().collect();
    if lines.len() <= max_lines {
        (diff.to_string(), false)
    } else {
        let mut out = lines[..max_lines].join("\n");
        out.push_str(&format!(
            "\n… ({} baris lagi dipotong)",
            lines.len() - max_lines
        ));
        (out, true)
    }
}

fn short_hash(hash: &Option<String>) -> String {
    match hash {
        Some(value) if value.len() > 12 => format!("{}…", &value[..12]),
        Some(value) => value.clone(),
        None => "(tidak ada)".to_string(),
    }
}

fn tools_catalog() -> Value {
    json!([
        {
            "name": "snapback_checkpoint",
            "title": "Checkpoint Snapback",
            "description": "Buat snapshot/checkpoint lokal proyek dengan alasan dari prompt AI. Gunakan sebelum atau sesudah langkah besar agar user bisa kembali ke titik aman ini.",
            "annotations": {
                "title": "Checkpoint Snapback",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek yang ada di disk." },
                    "reason": { "type": "string", "description": "Alasan/konteks perubahan dalam bahasa manusia (mis. 'Merapikan halaman login')." }
                },
                "required": ["project_path"]
            }
        },
        {
            "name": "snapback_begin_run",
            "title": "Mulai sesi Snapback",
            "description": "Mulai sesi agent / subagent yang tercatat untuk SATU tugas (bukan sekali per koneksi). Mengambil snapshot baseline dan mengembalikan run_id untuk end_run atau undo selektif.",
            "annotations": {
                "title": "Mulai sesi Snapback",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." },
                    "actor": { "type": "string", "description": "Nama agent/subagent, mis. 'claude-desktop' atau 'opencode/ui-fixer'." },
                    "task_summary": { "type": "string", "description": "Ringkasan tugas sesi ini." },
                    "parent_run_id": { "type": "string", "description": "Opsional: run_id sesi induk untuk hierarki Main Agent -> Subagent." }
                },
                "required": ["project_path", "actor", "task_summary"]
            }
        },
        {
            "name": "snapback_end_run",
            "title": "Akhiri sesi Snapback",
            "description": "Akhiri sesi agent / subagent segera setelah tugas selesai: mengambil snapshot akhir dan menghitung file yang tersentuh sesi tersebut.",
            "annotations": {
                "title": "Akhiri sesi Snapback",
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": false,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "run_id": { "type": "string", "description": "run_id yang dikembalikan snapback_begin_run." }
                },
                "required": ["run_id"]
            }
        },
        {
            "name": "snapback_list",
            "title": "Daftar snapshot Snapback",
            "description": "Tampilkan daftar snapshot proyek (terbaru dulu) beserta ringkasan bahasa manusia, label, dan jumlah perubahan. Hanya membaca; tidak mendaftarkan atau memantau proyek.",
            "annotations": {
                "title": "Daftar snapshot Snapback",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Jumlah snapshot maksimal (default 20)." }
                },
                "required": ["project_path"]
            }
        },
        {
            "name": "snapback_runs",
            "title": "Daftar sesi Snapback",
            "description": "Tampilkan daftar sesi/run agent (baru dulu) beserta actor, waktu, tugas, status aktif/selesai, dan file yang tersentuh (dibatasi agar hemat konteks). Hanya membaca; tidak mendaftarkan atau memantau proyek. Gunakan untuk menemukan run_id sebelum undo_run atau melihat file yang akan terdampak.",
            "annotations": {
                "title": "Daftar sesi Snapback",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Jumlah sesi maksimal (default 20)." }
                },
                "required": ["project_path"]
            }
        },
        {
            "name": "snapback_diff",
            "title": "Diff snapshot Snapback",
            "description": "Tampilkan daftar file dan diff baris untuk sebuah snapshot dibanding snapshot sebelumnya. Output dibatasi jumlah file dan baris per file (bisa dinaikkan lewat max_files/max_lines). Hanya membaca; tidak mendaftarkan atau memantau proyek.",
            "annotations": {
                "title": "Diff snapshot Snapback",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." },
                    "snapshot_id": { "type": "integer", "description": "ID snapshot yang ingin dilihat diff-nya." },
                    "max_files": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Jumlah file maksimal yang ditampilkan (default 12)." },
                    "max_lines": { "type": "integer", "minimum": 1, "maximum": 400, "description": "Jumlah baris diff maksimal per file (default 80)." }
                },
                "required": ["project_path", "snapshot_id"]
            }
        },
        {
            "name": "snapback_status",
            "title": "Status proyek Snapback",
            "description": "Ringkasan kondisi proyek: terdaftar di Snapback atau belum, watcher aktif/tidak, folder tersembunyi, jumlah snapshot, ringkasan terakhir, daftar run aktif, dan branch/status Git. Hanya membaca; tidak mendaftarkan atau memantau proyek.",
            "annotations": {
                "title": "Status proyek Snapback",
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." }
                },
                "required": ["project_path"]
            }
        },
        {
            "name": "snapback_restore",
            "title": "Pulihkan proyek Snapback",
            "description": "Kembalikan proyek atau sebagian file ke snapshot tertentu, atau undo satu run/subagent. Bersifat destruktif: sebelum memanggil, tampilkan daftar file yang akan dipulihkan/dihapus dan minta konfirmasi user; undo_run mencakup semua perubahan selama run termasuk editan manual. Hasil sukses berisi daftar file yang berubah dan pesan konteks untuk disinkronkan ke ingatan AI. Jika ada konflik atau agent masih menulis, hasil isError=true menjelaskan langkah berikutnya.",
            "annotations": {
                "title": "Pulihkan proyek Snapback",
                "readOnlyHint": false,
                "destructiveHint": true,
                "idempotentHint": false,
                "openWorldHint": false
            },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_path": { "type": "string", "description": "Path absolut folder proyek." },
                    "snapshot_id": { "type": "integer", "description": "ID snapshot tujuan (wajib untuk scope full_project / only_files)." },
                    "scope": {
                        "description": "Cakupan restore. Default full_project.",
                        "oneOf": [
                            {
                                "type": "object",
                                "properties": { "type": { "const": "full_project" } },
                                "required": ["type"]
                            },
                            {
                                "type": "object",
                                "properties": {
                                    "type": { "const": "only_files" },
                                    "rel_paths": { "type": "array", "items": { "type": "string" } }
                                },
                                "required": ["type", "rel_paths"]
                            },
                            {
                                "type": "object",
                                "properties": {
                                    "type": { "const": "undo_run" },
                                    "run_id": { "type": "string" }
                                },
                                "required": ["type", "run_id"]
                            }
                        ]
                    },
                    "force_overwrite_conflicts": { "type": "boolean", "description": "Timpa file yang berkonflik (default false)." },
                    "ignore_active_edits": { "type": "boolean", "description": "Abaikan peringatan agent yang masih menulis (default false)." },
                    "switch_branch": { "type": "boolean", "description": "Pindah ke branch Git milik snapshot sebelum memulihkan (default false)." },
                    "ignore_branch_mismatch": { "type": "boolean", "description": "Tetap pulihkan file saja walau branch snapshot berbeda dari branch aktif (default false)." },
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Khusus scope undo_run: batalkan hanya file tertentu yang disentuh run tersebut (path relatif proyek)."
                    }
                },
                "required": ["project_path"]
            }
        }
    ])
}

/// Entry point for `snapback mcp`.
pub async fn run() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    // Logging MUST go to stderr: stdout is reserved for JSON-RPC frames.
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .with_ansi(false)
        .try_init();

    let mut server = McpServer::new();

    // Activate Snapback in the background as soon as an MCP client connects.
    start_auto_watch();

    let result = serve_stdio(&mut server).await;
    server.finish_auto_run();
    result
}

async fn serve_stdio(server: &mut McpServer) -> Result<()> {
    let mut reader = BufReader::new(tokio::io::stdin()).lines();
    let mut writer = tokio::io::BufWriter::new(tokio::io::stdout());

    while let Some(line) = reader.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            server.handle_line(trimmed)
        })) {
            Ok(response) => response,
            Err(_) => Some(error_response(
                Value::Null,
                RpcError::new(-32603, "Internal error saat memproses pesan MCP"),
            )),
        };
        if let Some(response) = response {
            let mut serialized = serde_json::to_string(&response)?;
            serialized.push('\n');
            writer.write_all(serialized.as_bytes()).await?;
            writer.flush().await?;
        }
    }
    Ok(())
}
