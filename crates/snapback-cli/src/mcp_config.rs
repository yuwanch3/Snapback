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
    Hermes,
    OpenClaw,
    GeminiCli,
    Antigravity,
    QwenCode,
    VSCodeCopilot,
    Cline,
    KiloCode,
    Zed,
    LmStudio,
    Kiro,
    FactoryDroid,
    Goose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConfigFormat {
    Json,
    Json5,
    Toml,
    Yaml,
}

impl Client {
    pub const ALL: [Client; 19] = [
        Client::ClaudeDesktop,
        Client::ClaudeCode,
        Client::OpenCode,
        Client::Cursor,
        Client::Windsurf,
        Client::Codex,
        Client::Hermes,
        Client::OpenClaw,
        Client::GeminiCli,
        Client::Antigravity,
        Client::QwenCode,
        Client::VSCodeCopilot,
        Client::Cline,
        Client::KiloCode,
        Client::Zed,
        Client::LmStudio,
        Client::Kiro,
        Client::FactoryDroid,
        Client::Goose,
    ];

    pub fn parse(input: &str) -> Option<Client> {
        let normalized = input.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "claude-desktop" | "claude" => Some(Client::ClaudeDesktop),
            "claude-code" | "claudecode" => Some(Client::ClaudeCode),
            "opencode" | "open-code" => Some(Client::OpenCode),
            "cursor" => Some(Client::Cursor),
            "windsurf" => Some(Client::Windsurf),
            "codex" | "codex-desktop" | "chatgpt" | "chatgpt-desktop" => Some(Client::Codex),
            "hermes" | "hermes-agent" => Some(Client::Hermes),
            "openclaw" | "clawdbot" | "moltbot" => Some(Client::OpenClaw),
            "gemini" | "gemini-cli" => Some(Client::GeminiCli),
            "antigravity" | "antigravity-desktop" | "antigravity-cli" | "antigravity-ide"
            | "agy" | "google-antigravity" => Some(Client::Antigravity),
            "qwen" | "qwen-code" => Some(Client::QwenCode),
            "vscode" | "vscode-copilot" | "copilot" | "github-copilot" => {
                Some(Client::VSCodeCopilot)
            }
            "cline" => Some(Client::Cline),
            "kilo" | "kilo-code" => Some(Client::KiloCode),
            "zed" => Some(Client::Zed),
            "lmstudio" | "lm-studio" => Some(Client::LmStudio),
            "kiro" => Some(Client::Kiro),
            "factory" | "factory-droid" | "droid" => Some(Client::FactoryDroid),
            "goose" => Some(Client::Goose),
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
            Client::Hermes => "hermes",
            Client::OpenClaw => "openclaw",
            Client::GeminiCli => "gemini-cli",
            Client::Antigravity => "antigravity",
            Client::QwenCode => "qwen-code",
            Client::VSCodeCopilot => "vscode-copilot",
            Client::Cline => "cline",
            Client::KiloCode => "kilo-code",
            Client::Zed => "zed",
            Client::LmStudio => "lm-studio",
            Client::Kiro => "kiro",
            Client::FactoryDroid => "factory-droid",
            Client::Goose => "goose",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Client::ClaudeDesktop => "Claude Desktop",
            Client::ClaudeCode => "Claude Code",
            Client::OpenCode => "OpenCode",
            Client::Cursor => "Cursor",
            Client::Windsurf => "Windsurf",
            Client::Codex => "Codex / ChatGPT Desktop",
            Client::Hermes => "Hermes Agent",
            Client::OpenClaw => "OpenClaw",
            Client::GeminiCli => "Gemini CLI",
            Client::Antigravity => "Google Antigravity (Desktop / CLI)",
            Client::QwenCode => "Qwen Code",
            Client::VSCodeCopilot => "VS Code / GitHub Copilot",
            Client::Cline => "Cline",
            Client::KiloCode => "Kilo Code",
            Client::Zed => "Zed",
            Client::LmStudio => "LM Studio",
            Client::Kiro => "Kiro",
            Client::FactoryDroid => "Factory Droid",
            Client::Goose => "Goose",
        }
    }

    pub fn format(self) -> ConfigFormat {
        match self {
            Client::Codex => ConfigFormat::Toml,
            Client::Hermes | Client::Goose => ConfigFormat::Yaml,
            Client::OpenClaw | Client::KiloCode => ConfigFormat::Json5,
            _ => ConfigFormat::Json,
        }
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
            Client::Hermes => home.join(".hermes").join("config.yaml"),
            Client::OpenClaw => home.join(".openclaw").join("openclaw.json"),
            Client::GeminiCli => home.join(".gemini").join("settings.json"),
            Client::Antigravity => home
                .join(".gemini")
                .join("config")
                .join("mcp_config.json"),
            Client::QwenCode => home.join(".qwen").join("settings.json"),
            Client::VSCodeCopilot => home.join(".copilot").join("mcp-config.json"),
            Client::Cline => home
                .join(".cline")
                .join("data")
                .join("settings")
                .join("cline_mcp_settings.json"),
            Client::KiloCode => home
                .join(".config")
                .join("kilo")
                .join("kilo.jsonc"),
            Client::Zed => {
                if cfg!(windows) {
                    config_dir.join("Zed").join("settings.json")
                } else {
                    home.join(".config").join("zed").join("settings.json")
                }
            }
            Client::LmStudio => home.join(".lmstudio").join("mcp.json"),
            Client::Kiro => home.join(".kiro").join("settings").join("mcp.json"),
            Client::FactoryDroid => home.join(".factory").join("mcp.json"),
            Client::Goose => {
                if cfg!(windows) {
                    config_dir
                        .join("Block")
                        .join("goose")
                        .join("config")
                        .join("config.yaml")
                } else {
                    home.join(".config").join("goose").join("config.yaml")
                }
            }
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
        Client::OpenCode | Client::KiloCode => json!({
            "type": "local",
            "command": [command, "mcp"],
            "enabled": true
        }),
        Client::OpenClaw => json!({
            "command": command,
            "args": ["mcp"],
            "env": {},
            "enabled": true
        }),
        Client::Zed => json!({
            "command": command,
            "args": ["mcp"],
            "env": {}
        }),
        Client::Cursor | Client::VSCodeCopilot | Client::LmStudio => json!({
            "type": "stdio",
            "command": command,
            "args": ["mcp"]
        }),
        _ => json!({
            "command": command,
            "args": ["mcp"]
        }),
    }
}

fn json_container_path(client: Client) -> &'static [&'static str] {
    match client {
        Client::OpenCode | Client::KiloCode => &["mcp"],
        Client::OpenClaw => &["mcp", "servers"],
        Client::Zed => &["context_servers"],
        _ => &["mcpServers"],
    }
}

/// Build the JSON snippet for a nested container path, e.g.
/// `mcpServers.snapback` or `mcp.servers.snapback`.
fn json_snippet(client: Client, command: &str) -> Value {
    let entry = desired_json_entry(client, command);
    let mut leaf = Map::new();
    leaf.insert("snapback".to_string(), entry);
    let mut value = Value::Object(leaf);
    let path = json_container_path(client);
    for key in path.iter().rev() {
        let mut map = Map::new();
        map.insert((*key).to_string(), value);
        value = Value::Object(map);
    }
    value
}

fn toml_block(command: &str) -> String {
    // JSON string escaping is a valid subset of TOML basic-string escaping.
    let escaped = serde_json::to_string(command).unwrap_or_else(|_| "\"snapback\"".to_string());
    format!("[mcp_servers.snapback]\ncommand = {escaped}\nargs = [\"mcp\"]\n")
}

fn yaml_quoted(command: &str) -> String {
    serde_json::to_string(command).unwrap_or_else(|_| "\"snapback\"".to_string())
}

fn yaml_block(client: Client, command: &str) -> String {
    let escaped = yaml_quoted(command);
    match client {
        Client::Hermes => format!(
            "mcp_servers:\n  snapback:\n    command: {escaped}\n    args: [\"mcp\"]\n"
        ),
        Client::Goose => format!(
            "extensions:\n  snapback:\n    name: snapback\n    type: stdio\n    cmd: {escaped}\n    args: [\"mcp\"]\n    enabled: true\n    envs: {{}}\n"
        ),
        _ => String::new(),
    }
}

fn yaml_top_key(client: Client) -> &'static str {
    match client {
        Client::Hermes => "mcp_servers",
        Client::Goose => "extensions",
        _ => "",
    }
}

/// Snippet suitable for previewing (and for docs / manual setup).
fn snippet_value(client: Client, command: &str) -> Value {
    match client.format() {
        ConfigFormat::Toml => Value::String(toml_block(command)),
        ConfigFormat::Yaml => Value::String(yaml_block(client, command)),
        ConfigFormat::Json | ConfigFormat::Json5 => json_snippet(client, command),
    }
}

struct MergeOutcome {
    config: Value,
    changed: bool,
    /// True when the config already carried a `snapback` entry (which was
    /// stale and gets replaced). False means the entry is brand new.
    had_entry: bool,
}

/// Merge the Snapback MCP entry into an existing JSON config, preserving all
/// unrelated keys. Supports nested containers such as OpenClaw's
/// `mcp.servers`. Returns an error if an existing shape is incompatible.
fn merge_json_config(
    client: Client,
    existing: Option<&Value>,
    command: &str,
) -> Result<MergeOutcome> {
    let mut root = match existing {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(_) => bail!("config JSON yang ada bukan berupa object; file tidak diubah"),
        None => Value::Object(Map::new()),
    };
    let path = json_container_path(client);
    let mut cursor = root
        .as_object_mut()
        .ok_or_else(|| anyhow!("config JSON bukan object"))?;
    for key in &path[..path.len() - 1] {
        let entry = cursor
            .entry((*key).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            bail!("field '{key}' di config yang ada bukan berupa object; file tidak diubah");
        }
        cursor = entry
            .as_object_mut()
            .ok_or_else(|| anyhow!("field '{key}' bukan object"))?;
    }
    let last_key = path[path.len() - 1];
    let container = cursor
        .entry(last_key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !container.is_object() {
        bail!("field '{last_key}' di config yang ada bukan berupa object; file tidak diubah");
    }
    let entry = desired_json_entry(client, command);
    let container_map = container
        .as_object_mut()
        .ok_or_else(|| anyhow!("field '{last_key}' bukan object"))?;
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

/// Tolerant parser for JSON5/JSONC files: strips line/block comments and
/// trailing commas outside of strings, then delegates to `serde_json`.
fn parse_json5ish(text: &str) -> Result<Value, serde_json::Error> {
    if let Ok(value) = serde_json::from_str(text) {
        return Ok(value);
    }
    let cleaned = clean_json5(text);
    serde_json::from_str(&cleaned)
}

fn clean_json5(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            no_comments.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        no_comments.push(ch);
        i += 1;
    }

    // Remove trailing commas before `}` or `]` outside strings.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn codex_has_snapback(existing: &str) -> bool {
    existing.lines().any(|line| {
        let line = line.trim();
        line == "[mcp_servers.snapback]" || line.starts_with("[mcp_servers.snapback]")
    })
}

fn yaml_has_entry(existing: &str, top_key: &str, item: &str) -> bool {
    let lines: Vec<&str> = existing.lines().collect();
    let Some(start) = lines.iter().position(|line| {
        !line.starts_with(char::is_whitespace)
            && line
                .trim_start()
                .starts_with(&format!("{top_key}:"))
    }) else {
        return false;
    };
    let item_prefix = format!("{item}:");
    for line in lines.iter().skip(start + 1) {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            break;
        }
        if line.trim_start().starts_with(&item_prefix) {
            return true;
        }
    }
    false
}

/// Merge a nested mapping block into a YAML file without touching other keys.
/// Returns `None` when the snapback entry already exists.
fn merge_yaml_mapping(current: &str, full_block: &str, top_key: &str, item: &str) -> Option<String> {
    if yaml_has_entry(current, top_key, item) {
        return None;
    }
    let block_lines: Vec<&str> = full_block.lines().collect();
    if block_lines.is_empty() {
        return None;
    }
    let nested_lines = &block_lines[1..];
    let lines: Vec<&str> = current.lines().collect();
    let section_start = lines.iter().position(|line| {
        !line.starts_with(char::is_whitespace)
            && line
                .trim_start()
                .starts_with(&format!("{top_key}:"))
    });

    if let Some(start) = section_start {
        let mut end = lines.len();
        for (index, line) in lines.iter().enumerate().skip(start + 1) {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            if !line.starts_with(char::is_whitespace) {
                end = index;
                break;
            }
        }
        // Insert after the last content line of the section, before trailing
        // blank lines and before the next top-level key.
        let mut insert_at = end;
        while insert_at > start + 1 && lines[insert_at - 1].trim().is_empty() {
            insert_at -= 1;
        }
        let mut out = String::new();
        for line in &lines[..insert_at] {
            out.push_str(line);
            out.push('\n');
        }
        for line in nested_lines {
            out.push_str(line);
            out.push('\n');
        }
        for line in &lines[insert_at..] {
            out.push_str(line);
            out.push('\n');
        }
        return Some(out);
    }

    let mut out = current.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(full_block);
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Add,
    Update,
    AlreadyConfigured,
}

impl Status {
    pub(crate) fn as_str(self) -> &'static str {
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

#[derive(Clone)]
pub(crate) struct PlanEntry {
    pub client: Client,
    pub path: PathBuf,
    pub exists: bool,
    /// `None` when planning failed; see `error`.
    pub status: Option<Status>,
    pub snippet: Value,
    /// Merged file contents to write when installing.
    pub payload: Option<String>,
    pub backup_path: Option<PathBuf>,
    /// Why planning this config failed (file left untouched).
    pub error: Option<String>,
}

/// Resolved environment needed to plan and install MCP configs.
#[derive(Clone)]
pub(crate) struct McpEnv {
    pub home: PathBuf,
    pub config_dir: PathBuf,
    pub command: String,
}

impl McpEnv {
    pub(crate) fn resolve() -> Result<Self> {
        let locations = Locations::resolve()?;
        Ok(Self {
            home: locations.home,
            config_dir: locations.config_dir,
            command: snapback_command(),
        })
    }

    pub(crate) fn config_path(&self, client: Client) -> PathBuf {
        client.config_path(&self.home, &self.config_dir)
    }

    pub(crate) fn is_detected(&self, client: Client) -> bool {
        self.config_path(client).is_file()
    }
}

/// All clients whose config file exists right now.
pub(crate) fn detected_clients(env: &McpEnv) -> Vec<Client> {
    Client::ALL
        .iter()
        .copied()
        .filter(|client| env.is_detected(*client))
        .collect()
}

fn compute_plan(
    client: Client,
    path: &Path,
    exists: bool,
    command: &str,
) -> Result<(Status, Option<String>)> {
    let existing = if exists {
        Some(
            fs::read_to_string(path)
                .with_context(|| format!("gagal membaca {}", path.display()))?,
        )
    } else {
        None
    };
    let current = existing.as_deref().unwrap_or("");

    match client.format() {
        ConfigFormat::Toml => {
            if codex_has_snapback(current) {
                Ok((Status::AlreadyConfigured, None))
            } else {
                let mut merged = current.to_string();
                if !merged.is_empty() {
                    if !merged.ends_with('\n') {
                        merged.push('\n');
                    }
                    merged.push('\n');
                }
                merged.push_str(&toml_block(command));
                Ok((Status::Add, Some(merged)))
            }
        }
        ConfigFormat::Yaml => {
            let block = yaml_block(client, command);
            match merge_yaml_mapping(current, &block, yaml_top_key(client), "snapback") {
                Some(payload) => Ok((Status::Add, Some(payload))),
                None => Ok((Status::AlreadyConfigured, None)),
            }
        }
        ConfigFormat::Json | ConfigFormat::Json5 => {
            let existing_value = if current.trim().is_empty() {
                None
            } else {
                let parsed = if client.format() == ConfigFormat::Json5 {
                    parse_json5ish(current)
                } else {
                    serde_json::from_str::<Value>(current)
                };
                let value = parsed.with_context(|| {
                    format!(
                        "config {} bukan JSON/JSON5 yang valid; file tidak diubah",
                        path.display()
                    )
                })?;
                Some(value)
            };
            let merged = merge_json_config(client, existing_value.as_ref(), command)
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
            Ok((status, payload))
        }
    }
}

/// Build the plan for one client. Invalid configs become `error` entries so
/// callers can show the problem without touching the file.
pub(crate) fn plan_client(env: &McpEnv, client: Client) -> PlanEntry {
    let path = env.config_path(client);
    let exists = path.is_file();
    let snippet = snippet_value(client, &env.command);
    match compute_plan(client, &path, exists, &env.command) {
        Ok((status, payload)) => PlanEntry {
            client,
            path,
            exists,
            status: Some(status),
            snippet,
            payload,
            backup_path: None,
            error: None,
        },
        Err(err) => PlanEntry {
            client,
            path,
            exists,
            status: None,
            snippet,
            payload: None,
            backup_path: None,
            error: Some(format!("{err:#}")),
        },
    }
}

pub(crate) fn plan_clients(env: &McpEnv, clients: &[Client]) -> Vec<PlanEntry> {
    clients
        .iter()
        .map(|client| plan_client(env, *client))
        .collect()
}

/// Write the planned payload (with backup when the file exists).
pub(crate) fn install_entry(entry: &mut PlanEntry) -> Result<()> {
    let Some(payload) = entry.payload.clone() else {
        return Ok(());
    };
    write_with_backup(entry, &payload)
}

/// Plain-text rendering of a config snippet for previews.
pub(crate) fn snippet_text(snippet: &Value) -> String {
    match snippet {
        Value::String(text) => text.trim_end().to_string(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}

pub fn run(client: Option<String>, install: bool, json: bool) -> Result<i32> {
    let env = McpEnv::resolve()?;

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
        None => detected_clients(&env),
    };

    if selected.is_empty() {
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "detected": [],
                    "available": Client::ALL.iter().map(|c| {
                        let path = env.config_path(*c);
                        json!({
                            "client": c.id(),
                            "label": c.label(),
                            "config_path": path.to_string_lossy(),
                            "file_exists": path.exists(),
                            "snippet": snippet_value(*c, &env.command),
                        })
                    }).collect::<Vec<_>>(),
                }))?
            );
            return Ok(0);
        }
        println!("Tidak ada file konfigurasi MCP yang terdeteksi otomatis.");
        println!("Pilih client secara eksplisit dengan --client <id>, mis.: snapback mcp-config --client claude-desktop --install\n");
        print_client_table(&env, &selected);
        return Ok(0);
    }

    let mut plans = plan_clients(&env, &selected);
    for entry in &plans {
        if let Some(err) = &entry.error {
            bail!("{err}");
        }
    }

    if install {
        for entry in plans.iter_mut() {
            install_entry(entry)?;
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
                    "status": entry.status.map(Status::as_str).unwrap_or("error"),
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
        let status = entry.status.unwrap_or(Status::Add);
        println!(
            "{} ({})",
            entry.client.label(),
            entry.client.id()
        );
        println!("  Config : {}", entry.path.display());
        println!("  Status : {}", status.label(install));
        if let Some(backup) = &entry.backup_path {
            println!("  Backup : {}", backup.display());
        }
        if entry.payload.is_some() || status != Status::AlreadyConfigured {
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
    println!(
        "Tool MCP: checkpoint, begin/end run, list, runs, diff, status, restore (baca saja tanpa efek samping; restore destruktif dan minta konfirmasi). Auto-run sesi opsional: SNAPBACK_MCP_AUTO_RUN=1 (default mati)."
    );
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

fn print_client_table(env: &McpEnv, selected: &[Client]) {
    let clients: Vec<Client> = if selected.is_empty() {
        Client::ALL.to_vec()
    } else {
        selected.to_vec()
    };
    println!("Client yang didukung:");
    for client in clients {
        let path = env.config_path(client);
        println!(
            "  - {:<15} {}  ({}{})",
            client.id(),
            client.label(),
            path.display(),
            if path.exists() { ", terdeteksi" } else { ", belum ada" }
        );
        print_snippet(&snippet_value(client, &env.command), "      ");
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
        assert_eq!(Client::parse("codex"), Some(Client::Codex));
        assert_eq!(Client::parse("chatgpt-desktop"), Some(Client::Codex));
        assert_eq!(Client::parse("hermes-agent"), Some(Client::Hermes));
        assert_eq!(Client::parse("openclaw"), Some(Client::OpenClaw));
        assert_eq!(Client::parse("gemini"), Some(Client::GeminiCli));
        assert_eq!(Client::parse("antigravity"), Some(Client::Antigravity));
        assert_eq!(Client::parse("antigravity-desktop"), Some(Client::Antigravity));
        assert_eq!(Client::parse("antigravity-cli"), Some(Client::Antigravity));
        assert_eq!(Client::parse("agy"), Some(Client::Antigravity));
        assert_eq!(Client::parse("vscode"), Some(Client::VSCodeCopilot));
        assert_eq!(Client::parse("factory-droid"), Some(Client::FactoryDroid));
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
    fn merge_openclaw_nested_container() {
        let existing = json!({
            "gateway": { "port": 18789 },
            "mcp": { "servers": { "other": { "command": "other" } } }
        });
        let merged = merge_json_config(Client::OpenClaw, Some(&existing), "snapback").unwrap();
        assert!(merged.changed);
        assert_eq!(merged.config["gateway"]["port"], 18789);
        assert_eq!(merged.config["mcp"]["servers"]["other"]["command"], "other");
        assert_eq!(merged.config["mcp"]["servers"]["snapback"]["args"], json!(["mcp"]));
        assert_eq!(merged.config["mcp"]["servers"]["snapback"]["enabled"], true);
    }

    #[test]
    fn merge_zed_context_servers_and_stdio_clients() {
        let zed = merge_json_config(Client::Zed, None, "snapback").unwrap();
        assert_eq!(zed.config["context_servers"]["snapback"]["command"], "snapback");
        assert_eq!(zed.config["context_servers"]["snapback"]["args"], json!(["mcp"]));

        for client in [Client::Cursor, Client::VSCodeCopilot, Client::LmStudio] {
            let merged = merge_json_config(client, None, "snapback").unwrap();
            assert_eq!(merged.config["mcpServers"]["snapback"]["type"], "stdio");
        }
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

        let bad_nested = json!({ "mcp": "oops" });
        assert!(merge_json_config(Client::OpenClaw, Some(&bad_nested), "snapback").is_err());
    }

    #[test]
    fn parse_json5_comments_and_trailing_commas() {
        let text = r#"{
            // OpenClaw config can contain comments
            "mcp": {
                "servers": {
                    "other": { "command": "other", },
                },
            },
            /* block */ "theme": "dark",
        }"#;
        let value = parse_json5ish(text).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["mcp"]["servers"]["other"]["command"], "other");
    }

    #[test]
    fn codex_block_detection() {
        let block = toml_block("C:\\Program Files\\Snapback\\snapback.exe");
        assert!(block.contains("args = [\"mcp\"]"));
        assert!(codex_has_snapback("model = \"x\"\n[mcp_servers.snapback]\ncommand = \"snapback\"\n"));
        assert!(!codex_has_snapback("model = \"x\"\n[mcp_servers.other]\ncommand = \"y\"\n"));
    }

    #[test]
    fn json_snippet_nests_container_path_above_snapback_entry() {
        let agy = snippet_value(Client::Antigravity, "snapback");
        assert_eq!(agy["mcpServers"]["snapback"]["command"], "snapback");
        assert_eq!(agy["mcpServers"]["snapback"]["args"], json!(["mcp"]));
        assert!(agy.get("snapback").is_none());

        let claw = snippet_value(Client::OpenClaw, "snapback");
        assert_eq!(claw["mcp"]["servers"]["snapback"]["command"], "snapback");
        assert_eq!(claw["mcp"]["servers"]["snapback"]["enabled"], true);

        let zed = snippet_value(Client::Zed, "snapback");
        assert_eq!(zed["context_servers"]["snapback"]["command"], "snapback");
        assert!(zed["context_servers"]["snapback"].get("type").is_none());
    }

    #[test]
    fn yaml_merge_appends_and_inserts_into_existing_section() {
        let block = yaml_block(Client::Hermes, "C:\\Snapback\\snapback.exe");
        let fresh = merge_yaml_mapping("", &block, "mcp_servers", "snapback").unwrap();
        assert!(fresh.contains("mcp_servers:\n  snapback:"));
        assert!(merge_yaml_mapping(&fresh, &block, "mcp_servers", "snapback").is_none());

        let existing = "model: hermes\nmcp_servers:\n  other:\n    command: other\nlogging:\n  level: info\n";
        let merged = merge_yaml_mapping(existing, &block, "mcp_servers", "snapback").unwrap();
        assert!(merged.contains("  other:\n    command: other\n  snapback:\n"));
        assert!(merged.contains("logging:\n  level: info"));
        // Existing unrelated keys preserved.
        assert!(merged.starts_with("model: hermes\nmcp_servers:\n"));

        let goose = yaml_block(Client::Goose, "snapback");
        assert!(goose.contains("extensions:\n  snapback:\n"));
        assert!(goose.contains("cmd: \"snapback\""));
        assert!(goose.contains("envs: {}"));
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
        assert_eq!(Client::Hermes.config_path(home, cfg), home.join(".hermes/config.yaml"));
        assert_eq!(Client::OpenClaw.config_path(home, cfg), home.join(".openclaw/openclaw.json"));
        assert_eq!(Client::GeminiCli.config_path(home, cfg), home.join(".gemini/settings.json"));
        assert_eq!(
            Client::Antigravity.config_path(home, cfg),
            home.join(".gemini/config/mcp_config.json")
        );
        assert_eq!(Client::QwenCode.config_path(home, cfg), home.join(".qwen/settings.json"));
        assert_eq!(Client::VSCodeCopilot.config_path(home, cfg), home.join(".copilot/mcp-config.json"));
        assert_eq!(Client::KiloCode.config_path(home, cfg), home.join(".config/kilo/kilo.jsonc"));
        assert_eq!(Client::Kiro.config_path(home, cfg), home.join(".kiro/settings/mcp.json"));
        assert_eq!(Client::FactoryDroid.config_path(home, cfg), home.join(".factory/mcp.json"));
        #[cfg(windows)]
        assert_eq!(Client::Zed.config_path(home, cfg), cfg.join("Zed/settings.json"));
        #[cfg(not(windows))]
        assert_eq!(Client::Zed.config_path(home, cfg), home.join(".config/zed/settings.json"));
        #[cfg(windows)]
        assert_eq!(
            Client::Goose.config_path(home, cfg),
            cfg.join("Block/goose/config/config.yaml")
        );
        #[cfg(not(windows))]
        assert_eq!(
            Client::Goose.config_path(home, cfg),
            home.join(".config/goose/config.yaml")
        );
    }
}
