//! Safe configuration helper for connecting Snapback as an MCP server.
//!
//! Detects MCP config files of common AI clients, merges an entry running
//! `snapback mcp` without removing existing user configuration, and always
//! creates a timestamped backup before modifying an existing file.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeDesktop,
    ClaudeCode,
    OpenCode,
    Cursor,
    Windsurf,
    Codex,
}

impl Client {
    pub const ALL: [Client; 6] = [
        Client::ClaudeDesktop,
        Client::ClaudeCode,
        Client::OpenCode,
        Client::Cursor,
        Client::Windsurf,
        Client::Codex,
    ];

    pub fn parse(input: &str) -> Option<Client> {
        let normalized = input.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "claude-desktop" | "claude" => Some(Client::ClaudeDesktop),
            "claude-code" | "claudecode" => Some(Client::ClaudeCode),
            "opencode" | "open-code" => Some(Client::OpenCode),
            "cursor" => Some(Client::Cursor),
            "windsurf" => Some(Client::Windsurf),
            "codex" => Some(Client::Codex),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeDesktop => "claude-desktop",
            Client::ClaudeCode => "claude-code",
            Client::OpenCode => "opencode",
            Client::Cursor => "cursor",
            Client::Windsurf => "windsurf",
            Client::Codex => "codex",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Client::ClaudeDesktop => "Claude Desktop",
            Client::ClaudeCode => "Claude Code",
            Client::OpenCode => "OpenCode",
            Client::Cursor => "Cursor",
            Client::Windsurf => "Windsurf",
            Client::Codex => "Codex CLI",
        }
    }

    pub fn is_toml(self) -> bool {
        matches!(self, Client::Codex)
    }

    /// Resolve the config file location for this client.
    ///
    /// `home` is the user's home directory, `config_dir` the platform config
    /// directory (e.g. `~/.config` on Linux, `%APPDATA%` on Windows).
    pub fn config_path(self, home: &Path, config_dir: &Path) -> PathBuf {
        match self {
            Client::ClaudeDesktop => config_dir
                .join("Claude")
                .join("claude_desktop_config.json"),
            Client::ClaudeCode => home.join(".claude.json"),
            Client::OpenCode => home
                .join(".config")
                .join("opencode")
                .join("opencode.json"),
            Client::Cursor => home.join(".cursor").join("mcp.json"),
            Client::Windsurf => home
                .join(".codeium")
                .join("windsurf")
                .join("mcp_config.json"),
            Client::Codex => home.join(".codex").join("config.toml"),
        }
    }
}

/// Where the absolute paths for config discovery come from.
struct Locations {
    home: PathBuf,
    config_dir: PathBuf,
}

impl Locations {
    fn resolve() -> Result<Self> {
        if let Ok(root) = std::env::var("SNAPBACK_MCP_CONFIG_ROOT") {
            let root = root.trim();
            if !root.is_empty() {
                let root = PathBuf::from(root);
                return Ok(Self {
                    config_dir: root.clone(),
                    home: root,
                });
            }
        }
        let dirs = directories::BaseDirs::new()
            .ok_or_else(|| anyhow!("tidak dapat menentukan folder home pengguna"))?;
        Ok(Self {
            home: dirs.home_dir().to_path_buf(),
            config_dir: dirs.config_dir().to_path_buf(),
        })
    }
}

/// The command MCP clients should run: the current executable + `mcp`.
fn snapback_command() -> String {
    if let Ok(custom) = std::env::var("SNAPBACK_MCP_COMMAND") {
        let custom = custom.trim();
        if !custom.is_empty() {
            return custom.to_string();
        }
    }
    std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| "snapback".to_string())
}

/// Desired entry for JSON-based configs.
fn desired_json_entry(client: Client, command: &str) -> Value {
    match client {
        Client::OpenCode => json!({
            "type": "local",
            "command": [command, "mcp"],
            "enabled": true
        }),
        _ => json!({
            "command": command,
            "args": ["mcp"]
        }),
    }
}

fn json_container_key(client: Client) -> &'static str {
    match client {
        Client::OpenCode => "mcp",
        _ => "mcpServers",
    }
}

/// Snippet suitable for previewing (and for docs / manual setup).
fn snippet_value(client: Client, command: &str) -> Value {
    if client.is_toml() {
        Value::String(toml_block(command))
    } else {
        json!({ json_container_key(client): { "snapback": desired_json_entry(client, command) } })
    }
}

fn toml_block(command: &str) -> String {
    // JSON string escaping is a valid subset of TOML basic-string escaping.
    let escaped = serde_json::to_string(command).unwrap_or_else(|_| "\"snapback\"".to_string());
    format!("[mcp_servers.snapback]\ncommand = {escaped}\nargs = [\"mcp\"]\n")
}

struct MergeOutcome {
    config: Value,
    changed: bool,
    /// True when the config already carried a `snapback` entry (which was
    /// stale and gets replaced). False means the entry is brand new.
    had_entry: bool,
}

/// Merge the Snapback MCP entry into an existing JSON config, preserving all
/// unrelated keys. Returns an error if the existing document has an
/// incompatible shape (e.g. the root is an array, or the MCP table is not an
/// object).
fn merge_json_config(client: Client, existing: Option<&Value>, command: &str) -> Result<MergeOutcome> {
    let mut root = match existing {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(_) => bail!("config JSON yang ada bukan berupa object; file tidak diubah"),
        None => Value::Object(Map::new()),
    };
    let root_map = root
        .as_object_mut()
        .ok_or_else(|| anyhow!("config JSON bukan object"))?;
    let key = json_container_key(client);
    let container = root_map
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !container.is_object() {
        bail!("field '{key}' di config yang ada bukan berupa object; file tidak diubah");
    }
    let entry = desired_json_entry(client, command);
    let container_map = container
        .as_object_mut()
        .ok_or_else(|| anyhow!("field '{key}' bukan object"))?;
    let had_entry = container_map.contains_key("snapback");
    let changed = container_map.get("snapback") != Some(&entry);
    if changed {
        container_map.insert("snapback".to_string(), entry);
    }
    Ok(MergeOutcome {
        config: root,
        changed,
        had_entry,
    })
}

fn codex_has_snapback(existing: &str) -> bool {
    existing.lines().any(|line| {
        let line = line.trim();
        line == "[mcp_servers.snapback]" || line.starts_with("[mcp_servers.snapback]")
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Add,
    Update,
    AlreadyConfigured,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Add => "akan_ditambahkan",
            Status::Update => "akan_diperbarui",
            Status::AlreadyConfigured => "sudah_terpasang",
        }
    }

    fn label(self, installed: bool) -> &'static str {
        match (self, installed) {
            (Status::Add, false) => "akan ditambahkan",
            (Status::Add, true) => "ditambahkan",
            (Status::Update, false) => "akan diperbarui",
            (Status::Update, true) => "diperbarui",
            (Status::AlreadyConfigured, _) => "sudah terpasang",
        }
    }
}

struct PlanEntry {
    client: Client,
    path: PathBuf,
    exists: bool,
    status: Status,
    snippet: Value,
    /// Merged file contents to write when installing.
    payload: Option<String>,
    backup_path: Option<PathBuf>,
}

pub fn run(client: Option<String>, install: bool, json: bool) -> Result<i32> {
    let locations = Locations::resolve()?;
    let command = snapback_command();

    let selected: Vec<Client> = match client {
        Some(raw) => {
            let client = Client::parse(&raw).ok_or_else(|| {
                anyhow!(
                    "client tidak dikenal: '{raw}'. Pilihan: {}",
                    Client::ALL.iter().map(|c| c.id()).collect::<Vec<_>>().join(", ")
                )
            })?;
            vec![client]
        }
        None => Client::ALL
            .iter()
            .copied()
            .filter(|c| c.config_path(&locations.home, &locations.config_dir).exists())
            .collect(),
    };

    if selected.is_empty() {
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "detected": [],
                    "available": Client::ALL.iter().map(|c| {
                        let path = c.config_path(&locations.home, &locations.config_dir);
                        json!({
                            "client": c.id(),
                            "label": c.label(),
                            "config_path": path.to_string_lossy(),
                            "file_exists": path.exists(),
                            "snippet": snippet_value(*c, &command),
                        })
                    }).collect::<Vec<_>>(),
                }))?
            );
            return Ok(0);
        }
        println!("Tidak ada file konfigurasi MCP yang terdeteksi otomatis.");
        println!("Pilih client secara eksplisit dengan --client <id>, mis.: snapback mcp-config --client claude-desktop --install\n");
        print_client_table(&locations, &command, &selected);
        return Ok(0);
    }

    let mut plans: Vec<PlanEntry> = Vec::new();
    for client in &selected {
        let path = client.config_path(&locations.home, &locations.config_dir);
        let exists = path.is_file();
        let snippet = snippet_value(*client, &command);

        if client.is_toml() {
            let existing = if exists {
                Some(
                    fs::read_to_string(&path)
                        .with_context(|| format!("gagal membaca {}", path.display()))?,
                )
            } else {
                None
            };
            let current = existing.as_deref().unwrap_or("");
            let status = if codex_has_snapback(current) {
                Status::AlreadyConfigured
            } else {
                // No snapback block yet: the entry will be added, even when
                // the file already exists with unrelated settings.
                Status::Add
            };
            let payload = if status == Status::AlreadyConfigured {
                None
            } else {
                let mut merged = current.to_string();
                if !merged.is_empty() {
                    if !merged.ends_with('\n') {
                        merged.push('\n');
                    }
                    merged.push('\n');
                }
                merged.push_str(&toml_block(&command));
                Some(merged)
            };
            plans.push(PlanEntry {
                client: *client,
                path,
                exists,
                status,
                snippet,
                payload,
                backup_path: None,
            });
            continue;
        }

        let existing = if exists {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("gagal membaca {}", path.display()))?;
            if text.trim().is_empty() {
                None
            } else {
                let value: Value = serde_json::from_str(&text).with_context(|| {
                    format!(
                        "config {} bukan JSON yang valid; file tidak diubah",
                        path.display()
                    )
                })?;
                Some(value)
            }
        } else {
            None
        };
        let merged = merge_json_config(*client, existing.as_ref(), &command)
            .with_context(|| format!("gagal menyiapkan config {}", path.display()))?;
        let status = if !merged.changed {
            Status::AlreadyConfigured
        } else if merged.had_entry {
            Status::Update
        } else {
            Status::Add
        };
        let payload = if merged.changed {
            let mut text = serde_json::to_string_pretty(&merged.config)?;
            text.push('\n');
            Some(text)
        } else {
            None
        };
        plans.push(PlanEntry {
            client: *client,
            path,
            exists,
            status,
            snippet,
            payload,
            backup_path: None,
        });
    }

    if install {
        for entry in plans.iter_mut() {
            let Some(payload) = entry.payload.clone() else {
                continue;
            };
            write_with_backup(entry, &payload)?;
        }
    }

    if json {
        let items: Vec<Value> = plans
            .iter()
            .map(|entry| {
                json!({
                    "client": entry.client.id(),
                    "label": entry.client.label(),
                    "config_path": entry.path.to_string_lossy(),
                    "file_exists": entry.exists,
                    "status": entry.status.as_str(),
                    "installed": install && entry.payload.is_some(),
                    "changed": entry.payload.is_some(),
                    "snippet": entry.snippet,
                    "backup_path": entry.backup_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(0);
    }

    let mut changed_count = 0usize;
    for entry in &plans {
        println!(
            "{} ({})",
            entry.client.label(),
            entry.client.id()
        );
        println!("  Config : {}", entry.path.display());
        println!("  Status : {}", entry.status.label(install));
        if let Some(backup) = &entry.backup_path {
            println!("  Backup : {}", backup.display());
        }
        if entry.payload.is_some() || entry.status != Status::AlreadyConfigured {
            println!("  Entri  :");
            print_snippet(&entry.snippet, "    ");
        }
        if entry.payload.is_some() {
            changed_count += 1;
        }
        println!();
    }
    if install {
        println!(
            "Selesai: {changed_count} file config diperbarui. Jalankan ulang AI client agar MCP server `snapback` terbaca."
        );
    } else if changed_count > 0 {
        println!("Mode pratinjau: belum ada file yang diubah. Jalankan ulang dengan --install untuk menerapkan.");
    } else {
        println!("Semua config terpilih sudah berisi entri Snapback.");
    }
    Ok(0)
}

fn write_with_backup(entry: &mut PlanEntry, payload: &str) -> Result<()> {
    if let Some(parent) = entry.path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("gagal membuat folder {}", parent.display()))?;
    }
    if entry.path.is_file() {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let file_name = entry
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config".to_string());
        let backup = entry
            .path
            .with_file_name(format!("{file_name}.snapback-backup-{stamp}"));
        fs::copy(&entry.path, &backup).with_context(|| {
            format!(
                "gagal membuat backup {} sebelum mengubah config",
                backup.display()
            )
        })?;
        entry.backup_path = Some(backup);
    }
    write_atomic(&entry.path, payload)
}

fn write_atomic(path: &Path, payload: &str) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow!("path config tidak memiliki folder induk: {}", path.display()))?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config".to_string());
    let tmp = parent.join(format!(".{file_name}.snapback-tmp-{}", std::process::id()));
    fs::write(&tmp, payload).with_context(|| format!("gagal menulis {}", tmp.display()))?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            // Windows can refuse to replace an existing file in rare cases.
            if path.exists() {
                if let Err(remove_err) = fs::remove_file(path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(anyhow!(
                        "gagal mengganti {}: {first_err}; penghapusan file lama juga gagal: {remove_err}",
                        path.display()
                    ));
                }
                if let Err(rename_err) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(anyhow!(
                        "gagal memindahkan config sementara ke {}: {rename_err}",
                        path.display()
                    ));
                }
                Ok(())
            } else {
                let _ = fs::remove_file(&tmp);
                Err(anyhow!(
                    "gagal memindahkan config sementara ke {}: {first_err}",
                    path.display()
                ))
            }
        }
    }
}

fn print_snippet(snippet: &Value, indent: &str) {
    match snippet {
        Value::String(text) => {
            for line in text.lines() {
                println!("{indent}{line}");
            }
        }
        other => {
            let text = serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string());
            for line in text.lines() {
                println!("{indent}{line}");
            }
        }
    }
}

fn print_client_table(locations: &Locations, command: &str, selected: &[Client]) {
    let clients: Vec<Client> = if selected.is_empty() {
        Client::ALL.to_vec()
    } else {
        selected.to_vec()
    };
    println!("Client yang didukung:");
    for client in clients {
        let path = client.config_path(&locations.home, &locations.config_dir);
        println!(
            "  - {:<14} {}  ({}{})",
            client.id(),
            client.label(),
            path.display(),
            if path.exists() { ", terdeteksi" } else { ", belum ada" }
        );
        print_snippet(&snippet_value(client, command), "      ");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_client_aliases() {
        assert_eq!(Client::parse("claude-desktop"), Some(Client::ClaudeDesktop));
        assert_eq!(Client::parse("Claude_Code"), Some(Client::ClaudeCode));
        assert_eq!(Client::parse("opencode"), Some(Client::OpenCode));
        assert_eq!(Client::parse("nope"), None);
    }

    #[test]
    fn merge_preserves_existing_user_config() {
        let existing = json!({
            "theme": "dark",
            "mcpServers": {
                "other": { "command": "other-mcp", "args": ["serve"] }
            }
        });
        let merged = merge_json_config(Client::ClaudeDesktop, Some(&existing), "C:/bin/snapback.exe").unwrap();
        assert!(merged.changed);
        assert_eq!(merged.config["theme"], "dark");
        assert_eq!(merged.config["mcpServers"]["other"]["command"], "other-mcp");
        assert_eq!(
            merged.config["mcpServers"]["snapback"],
            json!({ "command": "C:/bin/snapback.exe", "args": ["mcp"] })
        );

        // Running it again is a no-op.
        let again = merge_json_config(Client::ClaudeDesktop, Some(&merged.config), "C:/bin/snapback.exe").unwrap();
        assert!(!again.changed);
        assert_eq!(again.config, merged.config);
    }

    #[test]
    fn merge_opencode_shape() {
        let merged = merge_json_config(Client::OpenCode, None, "snapback").unwrap();
        assert!(merged.changed);
        assert_eq!(merged.config["mcp"]["snapback"]["type"], "local");
        assert_eq!(merged.config["mcp"]["snapback"]["command"], json!(["snapback", "mcp"]));
        assert_eq!(merged.config["mcp"]["snapback"]["enabled"], true);
    }

    #[test]
    fn merge_updates_stale_entry() {
        let existing = json!({
            "mcpServers": { "snapback": { "command": "old-path", "args": ["mcp"] } }
        });
        let merged = merge_json_config(Client::Cursor, Some(&existing), "new-path").unwrap();
        assert!(merged.changed);
        assert!(merged.had_entry);
        assert_eq!(merged.config["mcpServers"]["snapback"]["command"], "new-path");

        // A missing entry inside an otherwise populated config is an addition.
        let unrelated = json!({
            "theme": "dark",
            "mcpServers": { "other": { "command": "other-mcp", "args": ["serve"] } }
        });
        let added = merge_json_config(Client::Cursor, Some(&unrelated), "new-path").unwrap();
        assert!(added.changed);
        assert!(!added.had_entry);
        assert_eq!(added.config["theme"], "dark");
        assert_eq!(added.config["mcpServers"]["other"]["command"], "other-mcp");
    }

    #[test]
    fn merge_rejects_incompatible_shapes() {
        let array = json!([1, 2, 3]);
        assert!(merge_json_config(Client::Cursor, Some(&array), "snapback").is_err());

        let bad_table = json!({ "mcpServers": [] });
        assert!(merge_json_config(Client::ClaudeDesktop, Some(&bad_table), "snapback").is_err());
    }

    #[test]
    fn codex_block_detection() {
        let block = toml_block("C:\\Program Files\\Snapback\\snapback.exe");
        assert!(block.contains("args = [\"mcp\"]"));
        assert!(codex_has_snapback("model = \"x\"\n[mcp_servers.snapback]\ncommand = \"snapback\"\n"));
        assert!(!codex_has_snapback("model = \"x\"\n[mcp_servers.other]\ncommand = \"y\"\n"));
    }

    #[test]
    fn config_paths_are_under_home_or_config_dir() {
        let home = Path::new("/home/u");
        let cfg = Path::new("/home/u/.config");
        assert!(Client::ClaudeDesktop.config_path(home, cfg).ends_with("Claude/claude_desktop_config.json"));
        assert_eq!(Client::ClaudeCode.config_path(home, cfg), home.join(".claude.json"));
        assert_eq!(Client::OpenCode.config_path(home, cfg), home.join(".config/opencode/opencode.json"));
        assert_eq!(Client::Cursor.config_path(home, cfg), home.join(".cursor/mcp.json"));
        assert_eq!(Client::Codex.config_path(home, cfg), home.join(".codex/config.toml"));
    }
}
