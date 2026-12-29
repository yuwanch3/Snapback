mod mcp;
mod mcp_config;
mod tui;

use anyhow::{anyhow, bail, Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use serde::de::DeserializeOwned;
use snapback_daemon::{request_auto, request_once, run_daemon, IpcError};
use snapback_protocol::{
    BranchEvent, ConflictFile, DaemonRequest, DaemonResponse, FileChangeKind, GcStats, GitStatus,
    ProjectInfo, RestoreResult, RestoreScope, RunInfo, Snapshot, SnapshotDiff,
};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(
    name = "snapback",
    version,
    about = "Snapback — mesin waktu lokal untuk vibe coding & multi-agent AI",
    long_about = "Snapback mengamati perubahan file proyek dan menyimpan snapshot lokal di luar folder proyek.\nSemua perintah otomatis menyalakan daemon snapbackd di background bila belum berjalan."
)]
pub(crate) struct Cli {
    /// Cetak output mentah dalam format JSON
    #[arg(long, global = true)]
    pub(crate) json: bool,

    #[command(subcommand)]
    pub(crate) command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Commands {
    /// Jalankan daemon Snapback (foreground)
    Daemon {
        #[arg(long)]
        data_dir: Option<PathBuf>,
        /// Hanya periksa apakah daemon sudah berjalan
        #[arg(long)]
        status: bool,
        /// Hentikan daemon Snapback yang sedang berjalan
        #[arg(long, conflicts_with = "status")]
        stop: bool,
    },
    /// Mulai memantau folder project (Passive Watcher)
    Watch {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Ikut pantau file/folder tersembunyi (mis. .git, .github, .vscode)
        #[arg(long, conflicts_with = "no_hidden")]
        hidden: bool,
        /// Matikan pemantauan folder tersembunyi (default)
        #[arg(long, conflicts_with = "hidden")]
        no_hidden: bool,
        /// Segarkan pemantauan: pasang ulang watcher dan rekam perubahan yang terlewat
        #[arg(long)]
        refresh: bool,
    },
    /// Berhenti memantau folder project
    Unwatch {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Tampilkan snapshot project (terbaru dulu)
    List {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Buat checkpoint manual dengan ringkasan bahasa manusia
    Checkpoint {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value = "manual")]
        source: String,
        /// Alasan / label checkpoint (mis. dari AI agent)
        #[arg(long, alias = "label")]
        reason: Option<String>,
        /// Kaitkan dengan run / sesi agent tertentu
        #[arg(long)]
        run_id: Option<String>,
    },
    /// Simpan snapshot permanen agar tidak dihapus pembersihan otomatis
    Pin {
        snapshot_id: i64,
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },
    /// Lepas simpanan permanen sebuah snapshot
    Unpin {
        snapshot_id: i64,
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },
    /// Atur atau hapus label snapshot yang sudah ada
    Label {
        snapshot_id: i64,
        /// Teks label baru
        text: Option<String>,
        /// Hapus label snapshot
        #[arg(long, conflicts_with = "text")]
        clear: bool,
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },
    /// Hapus checkpoint ke sampah (bisa dipulihkan) atau permanen dengan --permanent --yes
    Delete {
        snapshot_id: i64,
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Hapus permanen tanpa lewat sampah (wajib disertai --yes)
        #[arg(long)]
        permanent: bool,
        /// Konfirmasi untuk penghapusan permanen
        #[arg(long)]
        yes: bool,
    },
    /// Kelola sampah checkpoint: daftar, pulihkan, atau hapus permanen
    Trash {
        #[command(subcommand)]
        command: TrashCommands,
        #[arg(long, default_value = ".", global = true)]
        path: PathBuf,
    },
    /// Lihat, buat, pindah, dan hapus branch Git proyek
    Branch {
        #[command(subcommand)]
        command: BranchCommands,
        #[arg(long, default_value = ".", global = true)]
        path: PathBuf,
    },
    /// Hapus proyek dari Snapback (file proyek di disk tidak pernah dihapus)
    Project {
        #[command(subcommand)]
        command: ProjectCommands,
    },
    /// Kembalikan project ke snapshot tertentu (penuh, file terpilih, atau undo 1 run)
    Restore {
        /// ID snapshot tujuan (tidak wajib untuk --run)
        snapshot_id: Option<i64>,
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Hanya pulihkan file tertentu (pisahkan dengan koma atau ulangi flag).
        /// Dengan --run, membatasi undo ke file tertentu milik run tersebut
        #[arg(long, value_delimiter = ',')]
        files: Vec<PathBuf>,
        /// Undo hanya perubahan yang dibuat oleh run / subagent ini
        #[arg(long)]
        run: Option<String>,
        /// Timpa file yang berkonflik
        #[arg(long)]
        force: bool,
        /// Abaikan peringatan agent yang masih aktif menulis
        #[arg(long)]
        ignore_active: bool,
        /// Pindah ke branch Git milik snapshot sebelum memulihkan file
        #[arg(long)]
        switch_branch: bool,
        /// Tetap pulihkan file saja walau branch snapshot berbeda
        #[arg(long)]
        ignore_branch: bool,
    },
    /// Tampilkan diff baris untuk sebuah snapshot
    Diff {
        snapshot_id: i64,
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },
    /// Tampilkan daftar sesi / subagent run
    Runs {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Bungkus program agent apa pun: pantau project, buat checkpoint awal, dan wariskan SNAPBACK_SESSION_ID
    Run {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Perintah agent, mis.: snapback run -- opencode
        #[arg(last = true, required = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Lifecycle hook untuk subagent (start / end)
    Hook {
        #[arg(long, value_enum)]
        event: HookEvent,
        #[arg(long, default_value = ".")]
        path: PathBuf,
        #[arg(long)]
        actor: Option<String>,
        #[arg(long)]
        parent_run: Option<String>,
        #[arg(long)]
        run_id: Option<String>,
        #[arg(long)]
        task: Option<String>,
    },
    /// Jalankan MCP server lewat stdio (JSON-RPC 2.0)
    Mcp,
    /// Bersihkan snapshot lama dan blob yatim
    Gc,
    /// Status daemon dan project yang terdaftar
    Status,
    /// Deteksi / pasang Snapback sebagai MCP server di config AI agent
    McpConfig {
        /// claude-desktop, claude-code, opencode, cursor, windsurf, codex, hermes,
        /// openclaw, antigravity, gemini-cli, qwen-code, vscode-copilot, cline,
        /// kilo-code, zed, lm-studio, kiro, factory-droid, goose
        #[arg(long)]
        client: Option<String>,
        /// Tulis perubahan ke file config (default: hanya tampilkan rencana)
        #[arg(long)]
        install: bool,
    },
    /// Buka ringkasan versi
    Version,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum HookEvent {
    SubagentStart,
    SubagentEnd,
}

#[derive(Subcommand, Debug)]
pub(crate) enum TrashCommands {
    /// Tampilkan checkpoint yang ada di sampah
    List {
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Pulihkan checkpoint dari sampah
    Restore { snapshot_id: i64 },
    /// Hapus permanen checkpoint di sampah (tidak bisa dibatalkan)
    Purge {
        snapshot_id: i64,
        /// Konfirmasi penghapusan permanen
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum BranchCommands {
    /// Tampilkan branch Git dan branch aktif
    List,
    /// Buat branch baru (opsional langsung pindah dengan --switch)
    Create {
        name: String,
        #[arg(long)]
        switch: bool,
    },
    /// Pindah ke branch lain
    Switch { name: String },
    /// Hapus branch yang sudah di-merge (aman, tanpa force)
    Delete { name: String },
    /// Tampilkan riwayat event branch di timeline
    Events {
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
}

#[derive(Subcommand, Debug)]
pub(crate) enum ProjectCommands {
    /// Daftar proyek aktif dan yang ada di sampah
    List {
        #[arg(long)]
        include_trash: bool,
    },
    /// Hapus proyek dari Snapback (default: pindah ke sampah, bisa dipulihkan)
    Remove {
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Hapus permanen riwayat proyek di Snapback (folder proyek tetap aman)
        #[arg(long)]
        permanent: bool,
        /// Konfirmasi untuk penghapusan permanen
        #[arg(long)]
        yes: bool,
    },
    /// Pulihkan proyek yang dihapus dari Snapback
    Restore {
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if cli.command.is_none() {
        if cli.json || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            let mut command = Cli::command();
            let _ = command.print_help();
            println!();
            std::process::exit(2);
        }
        match tui::run() {
            Ok(code) => std::process::exit(code),
            Err(err) => {
                eprintln!("Error: {err:#}");
                std::process::exit(1);
            }
        }
    }
    match run(cli).await {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("Error: {err:#}");
            std::process::exit(1);
        }
    }
}

async fn run(cli: Cli) -> Result<i32> {
    let Some(cli_command) = cli.command else {
        bail!("subcommand tidak diberikan");
    };
    match cli_command {
        Commands::Daemon { data_dir, status, stop } => {
            if stop {
                return stop_daemon(cli.json).await;
            }
            if status {
                let resp = request_auto(&DaemonRequest::DaemonStatus)
                    .map_err(|e| anyhow!("snapbackd tidak berjalan: {e}"))?;
                return print_status(cli.json, resp);
            }
            let filter = tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
            let _ = tracing_subscriber::fmt()
                .with_writer(std::io::stderr)
                .with_env_filter(filter)
                .try_init();
            run_daemon(data_dir, None).await?;
            Ok(0)
        }
        Commands::Version => {
            println!("snapback {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Commands::Mcp => {
            mcp::run().await?;
            Ok(0)
        }
        other => {
            let json = cli.json;
            tokio::task::spawn_blocking(move || run_sync(other, json))
                .await
                .context("tugas CLI gagal")?
        }
    }
}

async fn stop_daemon(json: bool) -> Result<i32> {
    // Never use request_auto here: starting a daemon just to stop it would be
    // pointless and would leave a fresh daemon behind when none was running.
    match request_once(&DaemonRequest::Shutdown) {
        Ok(DaemonResponse::Ok { .. }) => {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match request_once(&DaemonRequest::Ping) {
                    Err(IpcError::Io(_)) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&serde_json::json!({
                                    "stopped": true,
                                }))?
                            );
                        } else {
                            println!("snapbackd dihentikan.");
                        }
                        return Ok(0);
                    }
                    _ => {}
                }
                if Instant::now() >= deadline {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "stopped": false,
                                "error": "snapbackd masih berjalan setelah 5 detik",
                            }))?
                        );
                        return Ok(1);
                    }
                    bail!(
                        "snapbackd masih berjalan setelah 5 detik; hentikan manual dengan `taskkill /IM snapbackd.exe /F` (Windows) atau `pkill snapbackd` (Linux/macOS)."
                    );
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        }
        Ok(DaemonResponse::Err { message }) => {
            // An older daemon parses requests strictly and rejects the unknown
            // `shutdown` variant with an error response instead of closing.
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "stopped": false,
                        "error": "daemon versi lama tidak mengenal perintah berhenti",
                        "message": message,
                        "manual_windows": "taskkill /IM snapbackd.exe /F",
                        "manual_unix": "pkill snapbackd",
                    }))?
                );
                return Ok(1);
            }
            eprintln!(
                "snapbackd versi lama tidak mengenal perintah berhenti ({message})."
            );
            eprintln!("Hentikan daemon manual:");
            eprintln!("  Windows    : taskkill /IM snapbackd.exe /F");
            eprintln!("  Linux/macOS: pkill snapbackd");
            Ok(1)
        }
        Err(IpcError::Io(_)) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "stopped": false,
                        "running": false,
                    }))?
                );
            } else {
                println!("snapbackd tidak sedang berjalan.");
            }
            Ok(0)
        }
        Ok(other) => bail!("respons tidak terduga dari daemon: {other:?}"),
        Err(err) => Err(anyhow!("gagal menghubungi snapbackd: {err}")),
    }
}

fn run_sync(command: Commands, json: bool) -> Result<i32> {
    match command {
        Commands::Watch {
            path,
            hidden,
            no_hidden,
            refresh,
        } => cmd_watch(&path, hidden, no_hidden, refresh, json),
        Commands::Unwatch { path } => cmd_unwatch(&path, json),
        Commands::List { path, limit } => cmd_list(&path, limit, json),
        Commands::Checkpoint {
            path,
            source,
            reason,
            run_id,
        } => cmd_checkpoint(&path, &source, reason, run_id, json),
        Commands::Pin { snapshot_id, path } => cmd_set_pinned(&path, snapshot_id, true, json),
        Commands::Unpin { snapshot_id, path } => cmd_set_pinned(&path, snapshot_id, false, json),
        Commands::Label {
            snapshot_id,
            text,
            clear,
            path,
        } => cmd_set_label(&path, snapshot_id, text, clear, json),
        Commands::Restore {
            snapshot_id,
            path,
            files,
            run,
            force,
            ignore_active,
            switch_branch,
            ignore_branch,
        } => cmd_restore(
            snapshot_id,
            &path,
            files,
            run,
            force,
            ignore_active,
            switch_branch,
            ignore_branch,
            json,
        ),
        Commands::Delete {
            snapshot_id,
            path,
            permanent,
            yes,
        } => cmd_delete(&path, snapshot_id, permanent, yes, json),
        Commands::Trash { command, path } => cmd_trash(command, &path, json),
        Commands::Branch { command, path } => cmd_branch(command, &path, json),
        Commands::Project { command } => cmd_project(command, json),
        Commands::Diff { snapshot_id, path } => cmd_diff(&path, snapshot_id, json),
        Commands::Runs { path, limit } => cmd_runs(&path, limit, json),
        Commands::Run { root, command } => cmd_run(&root, command),
        Commands::Hook {
            event,
            path,
            actor,
            parent_run,
            run_id,
            task,
        } => cmd_hook(event, &path, actor, parent_run, run_id, task, json),
        Commands::Gc => cmd_gc(json),
        Commands::Status => {
            let resp = request_auto(&DaemonRequest::DaemonStatus)
                .map_err(|e| anyhow!("snapbackd tidak berjalan: {e}"))?;
            print_status(json, resp)
        }
        Commands::McpConfig { client, install } => cmd_mcp_config(client, install, json),
        Commands::Daemon { .. } | Commands::Mcp | Commands::Version => unreachable!("ditangani async"),
    }
}

// ---------------------------------------------------------------------- helpers

fn call_raw(request: &DaemonRequest) -> Result<DaemonResponse> {
    request_auto(request).map_err(|err| anyhow!("gagal menghubungi snapbackd: {err}"))
}

fn call_ok(request: DaemonRequest) -> Result<serde_json::Value> {
    match call_raw(&request)? {
        DaemonResponse::Ok { data } => Ok(data),
        DaemonResponse::Err { message } => bail!("{message}"),
        other => bail!("respons tidak terduga dari daemon: {other:?}"),
    }
}

fn expect_ok<T: DeserializeOwned>(request: DaemonRequest) -> Result<T> {
    let data = call_ok(request)?;
    serde_json::from_value(data).context("gagal membaca respons daemon")
}

pub(crate) fn format_datetime(ts_ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ts_ms)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| format!("ts={ts_ms}"))
}

pub(crate) fn short_hash(hash: &Option<String>) -> String {
    match hash {
        Some(value) if value.len() > 12 => format!("{}…", &value[..12]),
        Some(value) => value.clone(),
        None => "(tidak ada)".to_string(),
    }
}

pub(crate) fn change_marker(kind: FileChangeKind) -> &'static str {
    match kind {
        FileChangeKind::Added => "+",
        FileChangeKind::Modified => "~",
        FileChangeKind::Deleted => "-",
    }
}

pub(crate) fn change_label(kind: FileChangeKind) -> &'static str {
    match kind {
        FileChangeKind::Added => "Baru",
        FileChangeKind::Modified => "Diubah",
        FileChangeKind::Deleted => "Dihapus",
    }
}

pub(crate) fn kind_counts(snapshot: &Snapshot) -> (usize, usize, usize) {
    let mut added = 0;
    let mut modified = 0;
    let mut deleted = 0;
    for change in &snapshot.changes {
        match change.kind {
            FileChangeKind::Added => added += 1,
            FileChangeKind::Modified => modified += 1,
            FileChangeKind::Deleted => deleted += 1,
        }
    }
    (added, modified, deleted)
}

pub(crate) fn resolve_root(path: &std::path::Path) -> Result<PathBuf> {
    std::fs::canonicalize(path)
        .with_context(|| format!("folder project tidak ditemukan: {}", path.display()))
}

fn print_status(json: bool, resp: DaemonResponse) -> Result<i32> {
    match resp {
        DaemonResponse::Ok { data } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&data)?);
                return Ok(0);
            }
            println!("snapbackd berjalan (versi {})", data.get("version").and_then(|v| v.as_str()).unwrap_or("?"));
            println!("  PID      : {}", data.get("pid").and_then(|v| v.as_u64()).unwrap_or(0));
            println!("  Data dir : {}", data.get("data_dir").and_then(|v| v.as_str()).unwrap_or("?"));
            if let Some(projects) = data.get("projects").and_then(|v| v.as_array()) {
                if projects.is_empty() {
                    println!("  Project  : (belum ada)");
                } else {
                    println!("  Project  : {}", projects.len());
                    for project in projects {
                        println!(
                            "    - {} [{}]{}  snapshot: {}  {}",
                            project.get("name").and_then(|v| v.as_str()).unwrap_or("?"),
                            project.get("root_path").and_then(|v| v.as_str()).unwrap_or("?"),
                            if project.get("watched").and_then(|v| v.as_bool()).unwrap_or(false) {
                                " (dipantau)"
                            } else {
                                ""
                            },
                            project.get("snapshot_count").and_then(|v| v.as_u64()).unwrap_or(0),
                            project
                                .get("active_agent")
                                .and_then(|v| v.as_str())
                                .map(|a| format!("agent: {a}"))
                                .unwrap_or_default()
                        );
                    }
                }
            }
            Ok(0)
        }
        DaemonResponse::Err { message } => bail!("{message}"),
        other => bail!("respons tidak terduga: {other:?}"),
    }
}

// ---------------------------------------------------------------------- commands

fn cmd_watch(
    path: &std::path::Path,
    hidden: bool,
    no_hidden: bool,
    refresh: bool,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    // EnsureProject registers the folder without starting a watcher so the
    // hidden-folder preference can be persisted before the watcher spawns.
    let current: ProjectInfo = expect_ok(DaemonRequest::EnsureProject {
        root_path: root.clone(),
    })?;
    let desired_hidden = if hidden {
        Some(true)
    } else if no_hidden {
        Some(false)
    } else {
        None
    };
    if let Some(enabled) = desired_hidden {
        if current.watch_hidden != enabled {
            let _: ProjectInfo = expect_ok(DaemonRequest::SetWatchHidden {
                root_path: root.clone(),
                enabled,
            })?;
        }
    }
    let project: ProjectInfo = if refresh {
        expect_ok(DaemonRequest::RefreshWatch { root_path: root })?
    } else {
        expect_ok(DaemonRequest::WatchProject { root_path: root })?
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&project)?);
    } else {
        println!("Memantau: {}", project.root_path);
        println!("  Project : {} ({})", project.name, project.id);
        println!("  Snapshot: {}", project.snapshot_count);
        println!(
            "  Folder tersembunyi: {}",
            if project.watch_hidden {
                "dipantau (mis. .git, .github, .vscode; isi .git tidak ditimpa saat restore)"
            } else {
                "tidak dipantau (default)"
            }
        );
        if refresh {
            println!("  Pemantauan disegarkan; perubahan yang terlewat sudah diperiksa.");
        }
    }
    Ok(0)
}

fn cmd_unwatch(path: &std::path::Path, json: bool) -> Result<i32> {
    let root = resolve_root(path).unwrap_or_else(|_| path.to_path_buf());
    let data = call_ok(DaemonRequest::UnwatchProject { root_path: root })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&data)?);
    } else if data.get("unwatched").and_then(|v| v.as_bool()).unwrap_or(false) {
        println!("Berhenti memantau: {}", data.get("root_path").and_then(|v| v.as_str()).unwrap_or("?"));
    } else {
        println!("Project tersebut tidak sedang dipantau.");
    }
    Ok(0)
}

fn cmd_checkpoint(
    path: &std::path::Path,
    source: &str,
    reason: Option<String>,
    run_id: Option<String>,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    let snapshot: Snapshot = expect_ok(DaemonRequest::CreateCheckpoint {
        root_path: root,
        source: source.to_string(),
        label: reason,
        run_id,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else {
        println!(
            "Checkpoint #{} tersimpan — {}",
            snapshot.id, snapshot.summary
        );
        if let Some(label) = &snapshot.label {
            println!("  Label  : {label}");
        }
        println!(
            "  Waktu  : {}  Sumber: {}",
            format_datetime(snapshot.created_at),
            snapshot.source
        );
        println!(
            "  File   : {} dilacak, {} berubah",
            snapshot.files.len(),
            snapshot.changed_count
        );
        if let Some(branch) = &snapshot.git_branch {
            println!(
                "  Branch : {}{}",
                branch,
                snapshot
                    .git_head
                    .as_deref()
                    .map(|sha| format!(" @ {}", &sha[..sha.len().min(7)]))
                    .unwrap_or_default()
            );
        }
    }
    Ok(0)
}

fn cmd_set_pinned(
    path: &std::path::Path,
    snapshot_id: i64,
    pinned: bool,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    let snapshot: Snapshot = expect_ok(DaemonRequest::SetSnapshotPinned {
        root_path: root,
        snapshot_id,
        pinned,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else if snapshot.pinned {
        println!(
            "Snapshot #{} disimpan permanen (tidak akan dihapus pembersihan otomatis).",
            snapshot.id
        );
        if let Some(label) = &snapshot.label {
            println!("  Label  : {label}");
        }
    } else {
        println!("Snapshot #{} tidak lagi disimpan permanen.", snapshot.id);
        if snapshot.label.is_none() {
            println!(
                "  Catatan: snapshot ini tanpa label dan bisa dipangkas GC setelah melewati batas retensi."
            );
        }
    }
    Ok(0)
}

fn cmd_set_label(
    path: &std::path::Path,
    snapshot_id: i64,
    text: Option<String>,
    clear: bool,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    let label = if clear {
        None
    } else {
        match text {
            Some(text) if !text.trim().is_empty() => Some(text),
            _ => bail!("Sertakan teks label atau pakai --clear untuk menghapus label."),
        }
    };
    let snapshot: Snapshot = expect_ok(DaemonRequest::SetSnapshotLabel {
        root_path: root,
        snapshot_id,
        label,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else if let Some(label) = &snapshot.label {
        println!("Label snapshot #{} disimpan: \"{label}\"", snapshot.id);
    } else {
        println!("Label snapshot #{} dihapus.", snapshot.id);
    }
    if !json && !snapshot.pinned && snapshot.label.is_none() {
        println!(
            "  Catatan: snapshot ini tidak disimpan permanen dan bisa dipangkas GC setelah melewati batas retensi."
        );
    }
    Ok(0)
}

fn cmd_list(path: &std::path::Path, limit: usize, json: bool) -> Result<i32> {
    let root = resolve_root(path)?;
    let snapshots: Vec<Snapshot> =
        match expect_ok(DaemonRequest::ListSnapshots { root_path: root, limit }) {
            Ok(snapshots) => snapshots,
            Err(err) if err.to_string().contains("belum terdaftar") => {
                // A folder Snapback has never seen is not an error for `list`.
                if json {
                    println!("[]");
                } else {
                    println!(
                        "Belum ada snapshot. Jalankan `snapback watch` atau `snapback checkpoint`."
                    );
                }
                return Ok(0);
            }
            Err(err) => return Err(err),
        };
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshots)?);
        return Ok(0);
    }
    if snapshots.is_empty() {
        println!("Belum ada snapshot. Jalankan `snapback watch` atau `snapback checkpoint`.");
        return Ok(0);
    }
    for snapshot in &snapshots {
        let (added, modified, deleted) = kind_counts(snapshot);
        let mut tags = String::new();
        if snapshot.is_safety_backup {
            tags.push_str(" [safety]");
        }
        if snapshot.pinned {
            tags.push_str(" [disimpan]");
        }
        if snapshot.git_branch.is_some() {
            let branch = snapshot.git_branch.as_deref().unwrap_or("detached");
            let head = snapshot
                .git_head
                .as_deref()
                .map(|sha| format!("@{}", &sha[..sha.len().min(7)]))
                .unwrap_or_default();
            tags.push_str(&format!(" [⎇ {branch}{head}]"));
        }
        if let Some(label) = snapshot
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
        {
            tags.push_str(&format!(" [\"{label}\"]"));
        }
        println!(
            "#{}  {}  ({}){}{}",
            snapshot.id,
            format_datetime(snapshot.created_at),
            snapshot.source,
            tags,
            if snapshot.run_id.is_some() { " [run]" } else { "" }
        );
        println!("    {}", snapshot.summary);
        if !snapshot.changes.is_empty() {
            println!(
                "    +{added} baru  ~{modified} diubah  -{deleted} dihapus"
            );
            for change in snapshot.changes.iter().take(12) {
                println!(
                    "      {} {} ({})",
                    change_marker(change.kind),
                    change.rel_path,
                    change_label(change.kind)
                );
            }
            if snapshot.changes.len() > 12 {
                println!("      … dan {} file lainnya", snapshot.changes.len() - 12);
            }
        }
    }
    Ok(0)
}

fn cmd_diff(path: &std::path::Path, snapshot_id: i64, json: bool) -> Result<i32> {
    let root = resolve_root(path)?;
    let diff: SnapshotDiff = expect_ok(DaemonRequest::GetSnapshotDiff {
        root_path: root,
        snapshot_id,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&diff)?);
        return Ok(0);
    }
    if diff.files.is_empty() {
        println!("Snapshot #{} tidak mengubah file apa pun.", diff.snapshot_id);
        return Ok(0);
    }
    for file in &diff.files {
        println!(
            "{} {} ({})",
            change_marker(file.change),
            file.rel_path,
            change_label(file.change)
        );
        println!("{}", file.diff);
    }
    Ok(0)
}

fn cmd_runs(path: &std::path::Path, limit: usize, json: bool) -> Result<i32> {
    let root = resolve_root(path)?;
    let runs: Vec<RunInfo> = expect_ok(DaemonRequest::ListRuns {
        root_path: root,
        limit,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&runs)?);
        return Ok(0);
    }
    if runs.is_empty() {
        println!("Belum ada sesi agent yang tercatat.");
        return Ok(0);
    }
    for run in &runs {
        println!(
            "{}  {}  {}{}",
            run.id,
            if run.active { "AKTIF" } else { "selesai" },
            run.actor,
            run.parent_run_id
                .as_ref()
                .map(|p| format!("  (induk: {p})"))
                .unwrap_or_default()
        );
        if let Some(summary) = &run.task_summary {
            println!("    Tugas: {summary}");
        }
        if !run.touched_files.is_empty() {
            println!("    File tersentuh:");
            for change in &run.touched_files {
                println!(
                    "      {} {} ({})",
                    change_marker(change.kind),
                    change.rel_path,
                    change_label(change.kind)
                );
            }
        }
    }
    Ok(0)
}

fn print_branch_status(status: &GitStatus, json: bool) -> Result<i32> {
    if json {
        println!("{}", serde_json::to_string_pretty(status)?);
        return Ok(0);
    }
    if !status.is_repo {
        println!("Folder proyek ini bukan repositori Git.");
        return Ok(0);
    }
    let current = if status.detached {
        format!(
            "(detached @ {})",
            status
                .head
                .as_deref()
                .map(|h| &h[..h.len().min(7)])
                .unwrap_or("?")
        )
    } else {
        status
            .current_branch
            .clone()
            .unwrap_or_else(|| "(tanpa branch)".to_string())
    };
    println!("Repo Git : {}", status.repo_root.as_deref().unwrap_or("?"));
    println!("Branch   : {current}");
    if !status.can_manage {
        println!("Catatan  : folder proyek bukan root repo; kelola branch hanya baca-saja.");
    }
    if status.dirty {
        println!("Status   : ada perubahan belum di-commit");
    }
    if status.branches.is_empty() {
        println!("Belum ada branch (repositori mungkin belum punya commit).");
    } else {
        println!("Branch lokal ({}):", status.branches.len());
        for branch in &status.branches {
            println!(
                "  {} {}{}",
                if branch.is_current { "*" } else { " " },
                branch.name,
                branch
                    .head
                    .as_deref()
                    .map(|h| format!("  {}", &h[..h.len().min(7)]))
                    .unwrap_or_default()
            );
        }
    }
    Ok(0)
}

fn cmd_delete(
    path: &std::path::Path,
    snapshot_id: i64,
    permanent: bool,
    yes: bool,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    if permanent {
        if !yes {
            bail!(
                "Penghapusan permanen tidak bisa dibatalkan. Jalankan ulang dengan --yes bila yakin."
            );
        }
        let result: snapback_protocol::SnapshotPurgeResult = expect_ok(DaemonRequest::PurgeSnapshot {
            root_path: root,
            snapshot_id,
        })?;
        if json {
            println!("{}", serde_json::to_string_pretty(&result)?);
        } else {
            println!(
                "Snapshot #{} dihapus permanen ({} blob dibersihkan, {} byte dibebaskan).",
                result.snapshot_id, result.blobs_deleted, result.bytes_reclaimed
            );
        }
        return Ok(0);
    }
    let snapshot: Snapshot = expect_ok(DaemonRequest::TrashSnapshot {
        root_path: root,
        snapshot_id,
    })?;
    if json {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    } else {
        println!(
            "Snapshot #{} dipindahkan ke sampah. Pulihkan dengan `snapback trash restore {}` atau hapus permanen dengan `snapback trash purge {} --yes`.",
            snapshot.id, snapshot.id, snapshot.id
        );
    }
    Ok(0)
}

fn cmd_trash(command: TrashCommands, path: &std::path::Path, json: bool) -> Result<i32> {
    match command {
        TrashCommands::List { limit } => {
            let root = resolve_root(path)?;
            let snapshots: Vec<Snapshot> = expect_ok(DaemonRequest::ListTrashedSnapshots {
                root_path: root,
                limit,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snapshots)?);
            } else if snapshots.is_empty() {
                println!("Sampah kosong.");
            } else {
                for snapshot in &snapshots {
                    println!(
                        "#{}  dihapus {}  ({})  {}",
                        snapshot.id,
                        snapshot
                            .deleted_at
                            .map(format_datetime)
                            .unwrap_or_else(|| "?".to_string()),
                        snapshot.source,
                        snapshot.summary
                    );
                    if let Some(label) = &snapshot.label {
                        println!("    Label: {label}");
                    }
                }
            }
            Ok(0)
        }
        TrashCommands::Restore { snapshot_id } => {
            let root = resolve_root(path)?;
            let snapshot: Snapshot = expect_ok(DaemonRequest::RestoreTrashedSnapshot {
                root_path: root,
                snapshot_id,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snapshot)?);
            } else {
                println!("Snapshot #{} dipulihkan dari sampah.", snapshot.id);
            }
            Ok(0)
        }
        TrashCommands::Purge { snapshot_id, yes } => {
            let root = resolve_root(path)?;
            if !yes {
                bail!(
                    "Penghapusan permanen tidak bisa dibatalkan. Jalankan ulang dengan --yes bila yakin."
                );
            }
            let result: snapback_protocol::SnapshotPurgeResult = expect_ok(DaemonRequest::PurgeSnapshot {
                root_path: root,
                snapshot_id,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "Snapshot #{} dihapus permanen ({} blob dibersihkan, {} byte dibebaskan).",
                    result.snapshot_id, result.blobs_deleted, result.bytes_reclaimed
                );
            }
            Ok(0)
        }
    }
}

fn cmd_branch(command: BranchCommands, path: &std::path::Path, json: bool) -> Result<i32> {
    let root = resolve_root(path)?;
    match command {
        BranchCommands::List => {
            let status: GitStatus = expect_ok(DaemonRequest::ListBranches { root_path: root })?;
            print_branch_status(&status, json)
        }
        BranchCommands::Create { name, switch } => {
            let status: GitStatus = expect_ok(DaemonRequest::CreateBranch {
                root_path: root,
                name,
                switch,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!(
                    "Branch berhasil dibuat{}. Sekarang di: {}",
                    if switch { " dan dipilih" } else { "" },
                    status
                        .current_branch
                        .as_deref()
                        .unwrap_or("(detached)")
                );
            }
            if !json {
                print_branch_status(&status, false)?;
            }
            Ok(0)
        }
        BranchCommands::Switch { name } => {
            let status: GitStatus = expect_ok(DaemonRequest::SwitchBranch {
                root_path: root,
                name: name.clone(),
            })?;
            if !json {
                println!("Berhasil pindah ke branch: {}", name);
            }
            print_branch_status(&status, json)
        }
        BranchCommands::Delete { name } => {
            let status: GitStatus = expect_ok(DaemonRequest::DeleteBranch {
                root_path: root,
                name: name.clone(),
            })?;
            if !json {
                println!("Branch '{name}' dihapus (hanya branch yang sudah di-merge).");
            }
            print_branch_status(&status, json)
        }
        BranchCommands::Events { limit } => {
            let events: Vec<BranchEvent> = expect_ok(DaemonRequest::ListBranchEvents {
                root_path: root,
                limit,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&events)?);
            } else if events.is_empty() {
                println!("Belum ada event branch.");
            } else {
                for event in &events {
                    println!(
                        "#{}  {}  [{}]  {}",
                        event.id,
                        format_datetime(event.created_at),
                        event.source,
                        event.summary
                    );
                }
            }
            Ok(0)
        }
    }
}

fn cmd_project(command: ProjectCommands, json: bool) -> Result<i32> {
    match command {
        ProjectCommands::List { include_trash } => {
            let projects: Vec<ProjectInfo> = expect_ok(DaemonRequest::ListProjects {
                include_deleted: include_trash,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&projects)?);
            } else if projects.is_empty() {
                println!("Belum ada proyek terdaftar di Snapback.");
            } else {
                for project in &projects {
                    println!(
                        "{}{}  {}  ({} snapshot)",
                        project.name,
                        if project.deleted_at.is_some() {
                            " [sampah]"
                        } else {
                            ""
                        },
                        project.root_path,
                        project.snapshot_count
                    );
                }
            }
            Ok(0)
        }
        ProjectCommands::Remove {
            path,
            permanent,
            yes,
        } => {
            if permanent && !yes {
                bail!(
                    "Penghapusan permanen riwayat proyek tidak bisa dibatalkan (folder proyek di disk tetap aman). Jalankan ulang dengan --yes bila yakin."
                );
            }
            let root = resolve_root(&path)?;
            let data = call_ok(DaemonRequest::RemoveProject {
                root_path: root,
                permanent,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&data)?);
            } else if permanent {
                println!(
                    "Proyek dihapus permanen dari Snapback. Riwayat & snapshot di Snapback sudah dibersihkan; file proyek di disk TIDAK dihapus."
                );
            } else {
                println!(
                    "Proyek dipindahkan ke sampah Snapback (bisa dipulihkan dengan `snapback project restore --path ...`). File proyek di disk TIDAK dihapus."
                );
            }
            Ok(0)
        }
        ProjectCommands::Restore { path } => {
            let root = resolve_root(&path)?;
            let project: ProjectInfo = expect_ok(DaemonRequest::RestoreProject { root_path: root })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&project)?);
            } else {
                println!("Proyek '{}' dipulihkan ke Snapback.", project.name);
            }
            Ok(0)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_restore(
    snapshot_id: Option<i64>,
    path: &std::path::Path,
    files: Vec<PathBuf>,
    run: Option<String>,
    force: bool,
    ignore_active: bool,
    switch_branch: bool,
    ignore_branch_mismatch: bool,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    let scope = if let Some(run_id) = run {
        RestoreScope::UndoRun { run_id }
    } else if !files.is_empty() {
        RestoreScope::OnlyFiles {
            rel_paths: files.clone(),
        }
    } else {
        RestoreScope::FullProject
    };
    // With `--run`, `--files` narrows the undo to specific files of that run.
    let filter_rel_paths = if matches!(scope, RestoreScope::UndoRun { .. }) && !files.is_empty() {
        Some(files.clone())
    } else {
        None
    };
    let target_snapshot_id = match (&scope, snapshot_id) {
        (RestoreScope::UndoRun { .. }, _) => snapshot_id.unwrap_or(0),
        (_, Some(id)) => id,
        (_, None) => bail!("ID snapshot wajib diisi (kecuali memakai --run)"),
    };

    let request = DaemonRequest::Restore {
        root_path: root,
        target_snapshot_id,
        scope,
        force_overwrite_conflicts: force,
        ignore_active_edits: ignore_active,
        filter_rel_paths,
        switch_branch,
        ignore_branch_mismatch,
    };

    match call_raw(&request)? {
        DaemonResponse::Ok { data } => {
            let result: RestoreResult = serde_json::from_value(data)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("Berhasil! {}", result.summary);
                if !result.restored_files.is_empty() {
                    println!("  Dipulihkan : {}", result.restored_files.join(", "));
                }
                if !result.deleted_files.is_empty() {
                    println!("  Dihapus    : {}", result.deleted_files.join(", "));
                }
                if !result.skipped_files.is_empty() {
                    println!("  Dilewati   : {}", result.skipped_files.join(", "));
                }
                if let Some(safety) = result.safety_backup_id {
                    println!("  Safety backup: #{safety}");
                }
                if let Some(post) = result.post_restore_snapshot_id {
                    println!("  Snapshot baru: #{post}");
                }
                println!("\n--- Pesan untuk AI ---\n{}", result.message_for_ai);
            }
            Ok(0)
        }
        DaemonResponse::Conflict { conflicts } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "conflict",
                        "conflicts": conflicts,
                    }))?
                );
            } else {
                print_conflicts(&conflicts);
            }
            Ok(2)
        }
        DaemonResponse::ActiveEditWarning { last_activity_ms } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "active_edit_warning",
                        "last_activity_ms": last_activity_ms,
                    }))?
                );
            } else {
                println!(
                    "Peringatan: agent sepertinya masih menulis (aktivitas file terakhir {} ms lalu).",
                    last_activity_ms
                );
                println!("Tunggu beberapa detik lalu coba lagi, atau jalankan ulang dengan --ignore-active.");
            }
            Ok(3)
        }
        DaemonResponse::BranchMismatch {
            current_branch,
            snapshot_branch,
            can_switch,
            message,
        } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "branch_mismatch",
                        "current_branch": current_branch,
                        "snapshot_branch": snapshot_branch,
                        "can_switch": can_switch,
                        "message": message,
                    }))?
                );
            } else {
                println!("Peringatan branch: {message}");
                println!("Restore belum dilakukan. Pilih salah satu:");
                if can_switch {
                    println!(
                        "  - Pindah ke branch '{snapshot_branch}' lalu pulihkan: tambahkan --switch-branch"
                    );
                }
                println!("  - Pulihkan file saja tanpa pindah branch: tambahkan --ignore-branch");
            }
            Ok(4)
        }
        DaemonResponse::Err { message } => bail!("{message}"),
    }
}

fn print_conflicts(conflicts: &[ConflictFile]) {
    println!("Konflik terdeteksi — file berikut sudah berubah lagi setelah sesi tersebut:");
    for conflict in conflicts {
        println!(
            "  - {} (sekarang: {}, diharapkan: {}) — {}",
            conflict.rel_path,
            short_hash(&conflict.current_hash),
            short_hash(&conflict.expected_hash),
            conflict.reason
        );
    }
    println!("Jalankan ulang dengan --force untuk menimpa perubahan tersebut, atau pilih file lain dengan --files (hanya untuk restore snapshot).");
}

fn cmd_run(root: &std::path::Path, command: Vec<String>) -> Result<i32> {
    let root = resolve_root(root)?;
    let program = command
        .first()
        .cloned()
        .ok_or_else(|| anyhow!("perintah kosong; contoh: snapback run -- opencode"))?;

    let _: ProjectInfo = expect_ok(DaemonRequest::WatchProject {
        root_path: root.clone(),
    })?;
    let _: Snapshot = expect_ok(DaemonRequest::CreateCheckpoint {
        root_path: root.clone(),
        source: "cli:wrap".to_string(),
        label: Some(format!("Sebelum menjalankan {program}")),
        run_id: None,
    })?;
    let _: ProjectInfo = expect_ok(DaemonRequest::SetActiveAgent {
        root_path: root.clone(),
        agent_name: Some(program.clone()),
    })?;

    let parent_run_id = std::env::var("SNAPBACK_SESSION_ID")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::env::var("SNAPBACK_RUN_ID")
                .ok()
                .filter(|v| !v.trim().is_empty())
        });
    let run: RunInfo = expect_ok(DaemonRequest::BeginRun {
        root_path: root.clone(),
        parent_run_id,
        actor: program.clone(),
        task_summary: Some(format!("Menjalankan {program}")),
    })?;

    let spawn_result = Command::new(&program)
        .args(&command[1..])
        .env("SNAPBACK_SESSION_ID", &run.id)
        .env("SNAPBACK_RUN_ID", &run.id)
        .env("SNAPBACK_PROJECT_ROOT", &root)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn();

    let mut child = match spawn_result {
        Ok(child) => child,
        Err(err) => {
            let _ = call_ok(DaemonRequest::EndRun {
                run_id: run.id.clone(),
            });
            let _ = call_ok(DaemonRequest::SetActiveAgent {
                root_path: root,
                agent_name: None,
            });
            bail!("gagal menjalankan `{program}`: {err}");
        }
    };

    let status = child.wait();
    if let Err(err) = call_ok(DaemonRequest::EndRun {
        run_id: run.id.clone(),
    }) {
        eprintln!("Snapback: gagal menutup sesi {}: {err}", run.id);
    }
    let _ = call_ok(DaemonRequest::SetActiveAgent {
        root_path: root,
        agent_name: None,
    });

    let status = status.context("gagal menunggu proses agent selesai")?;
    Ok(status.code().unwrap_or(1))
}

#[allow(clippy::too_many_arguments)]
fn cmd_hook(
    event: HookEvent,
    path: &std::path::Path,
    actor: Option<String>,
    parent_run: Option<String>,
    run_id: Option<String>,
    task: Option<String>,
    json: bool,
) -> Result<i32> {
    let root = resolve_root(path)?;
    let actor = actor
        .or_else(|| std::env::var("SNAPBACK_AGENT").ok())
        .filter(|a| !a.trim().is_empty())
        .unwrap_or_else(|| "subagent".to_string());

    match event {
        HookEvent::SubagentStart => {
            let parent = parent_run
                .or_else(|| std::env::var("SNAPBACK_RUN_ID").ok())
                .or_else(|| std::env::var("SNAPBACK_SESSION_ID").ok())
                .filter(|v| !v.trim().is_empty());
            let run: RunInfo = expect_ok(DaemonRequest::BeginRun {
                root_path: root,
                parent_run_id: parent,
                actor,
                task_summary: task,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&run)?);
            } else {
                // Only the run ID goes to stdout so hooks can capture it:
                // RUN_ID=$(snapback hook --event subagent-start --actor ui-fixer)
                println!("{}", run.id);
            }
            Ok(0)
        }
        HookEvent::SubagentEnd => {
            let resolved_run = match run_id
                .or_else(|| std::env::var("SNAPBACK_RUN_ID").ok())
                .or_else(|| std::env::var("SNAPBACK_SUBAGENT_RUN_ID").ok())
                .filter(|v| !v.trim().is_empty())
            {
                Some(id) => id,
                None => {
                    let parent = parent_run
                        .or_else(|| std::env::var("SNAPBACK_RUN_ID").ok())
                        .or_else(|| std::env::var("SNAPBACK_SESSION_ID").ok())
                        .filter(|v| !v.trim().is_empty());
                    let runs: Vec<RunInfo> = expect_ok(DaemonRequest::ListRuns {
                        root_path: root,
                        limit: 100,
                    })?;
                    let active: Vec<&RunInfo> = runs.iter().filter(|r| r.active).collect();
                    let candidate = if let Some(parent) = parent {
                        active
                            .iter()
                            .filter(|r| r.parent_run_id.as_deref() == Some(parent.as_str()))
                            .filter(|r| {
                                actor == "subagent"
                                    || r.actor == actor
                                    || r.actor.ends_with(&format!("/{actor}"))
                            })
                            .max_by_key(|r| r.started_at)
                            .copied()
                    } else {
                        None
                    };
                    let candidate = candidate.or_else(|| {
                        if active.len() == 1 {
                            Some(active[0])
                        } else {
                            None
                        }
                    });
                    match candidate {
                        Some(run) => run.id.clone(),
                        None => bail!(
                            "tidak dapat menentukan run subagent yang aktif; berikan --run-id secara eksplisit"
                        ),
                    }
                }
            };
            let run: RunInfo = expect_ok(DaemonRequest::EndRun {
                run_id: resolved_run,
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&run)?);
            } else {
                println!("Sesi {} selesai ({} file tersentuh).", run.actor, run.touched_files.len());
            }
            Ok(0)
        }
    }
}

fn cmd_gc(json: bool) -> Result<i32> {
    let stats: GcStats = expect_ok(DaemonRequest::Gc)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&stats)?);
    } else {
        println!(
            "GC selesai: {} snapshot dihapus, {} blob yatim dihapus ({} byte dibebaskan).",
            stats.snapshots_deleted, stats.blobs_deleted, stats.bytes_reclaimed
        );
    }
    Ok(0)
}

fn cmd_mcp_config(client: Option<String>, install: bool, json: bool) -> Result<i32> {
    mcp_config::run(client, install, json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_without_subcommand_as_menu_request() {
        let cli = Cli::try_parse_from(["snapback"]).expect("snapback alone must parse");
        assert!(cli.command.is_none());
        assert!(!cli.json);
    }

    #[test]
    fn parses_json_flag_without_subcommand() {
        let cli = Cli::try_parse_from(["snapback", "--json"]).expect("--json alone must parse");
        assert!(cli.command.is_none());
        assert!(cli.json);
    }

    #[test]
    fn parses_subcommand_as_before() {
        let cli = Cli::try_parse_from(["snapback", "version"]).expect("version must parse");
        assert!(matches!(cli.command, Some(Commands::Version)));
    }

    #[test]
    fn parses_run_with_separator() {
        let cli = Cli::try_parse_from(["snapback", "run", "--", "agent", "--flag", "x"])
            .expect("run with -- must parse");
        match cli.command {
            Some(Commands::Run { root, command }) => {
                assert_eq!(root, std::path::PathBuf::from("."));
                assert_eq!(command, vec!["agent".to_string(), "--flag".to_string(), "x".to_string()]);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
