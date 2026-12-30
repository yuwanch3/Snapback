<p align="right"><strong>English</strong> · <a href="mcp-configs.md">Bahasa Indonesia</a></p>

# Snapback MCP configuration

Snapback provides a local MCP server via the `snapback mcp` subcommand (**stdio** transport, JSON-RPC 2.0, one JSON message per line). All logs from this command go to `stderr`, so `stdout` contains only JSON-RPC frames.

There are two ways to install it:

1. **Automatic (recommended):**
   ```bash
   snapback mcp-config                                # see detected configs (preview)
   snapback mcp-config --client claude-desktop --install
   snapback mcp-config --install                      # install to every detected config
   ```
   This helper creates a `*.snapback-backup-YYYYMMDD-HHMMSS` backup before writing, merges without removing other configuration (JSON/JSON5/TOML/YAML), and is safe to run repeatedly (it does not duplicate entries). Entry statuses: `akan ditambahkan`, `akan diperbarui` (a Snapback entry exists but the binary path differs), or `sudah terpasang`.
   For testing, `SNAPBACK_MCP_CONFIG_ROOT` overrides the config search root and `SNAPBACK_MCP_COMMAND` overrides the command that gets written.
2. **Manual:** copy the example below into your AI client's configuration file. Replace the absolute path to `snapback` with the binary location on your computer (e.g. the output of `where snapback` on Windows or `which snapback` on macOS/Linux).

> After changing the config, close and reopen the AI client app (or reload the window/agent) so the `snapback` MCP server gets registered. Do not add flags that print anything to `stdout` when running `snapback mcp`.

## Quick list

| Client | `--client` ID (aliases) | Config location | Format |
|---|---|---|---|
| Claude Desktop | `claude-desktop` (`claude`) | Windows: `%APPDATA%\Claude\claude_desktop_config.json` · macOS: `~/Library/Application Support/Claude/claude_desktop_config.json` · Linux: `~/.config/Claude/claude_desktop_config.json` | JSON `mcpServers` |
| Claude Code | `claude-code` (`claudecode`) | `~/.claude.json` | JSON `mcpServers` |
| OpenCode | `opencode` (`open-code`) | `~/.config/opencode/opencode.json` (Windows: `C:\Users\<name>\.config\opencode\opencode.json`) | JSON `mcp` (`type: "local"`, `command: [..]`) |
| Cursor | `cursor` | `~/.cursor/mcp.json` | JSON `mcpServers` (`type: "stdio"`) |
| Windsurf | `windsurf` | `~/.codeium/windsurf/mcp_config.json` | JSON `mcpServers` |
| Codex / ChatGPT Desktop | `codex` (`chatgpt`, `chatgpt-desktop`, `codex-desktop`) | `~/.codex/config.toml` | TOML `[mcp_servers.snapback]` |
| Hermes Agent | `hermes` (`hermes-agent`) | `~/.hermes/config.yaml` | YAML `mcp_servers.snapback` |
| OpenClaw | `openclaw` (`clawdbot`, `moltbot`) | `~/.openclaw/openclaw.json` | JSON5 `mcp.servers.snapback` |
| Google Antigravity (Desktop / CLI / IDE) | `antigravity` (`antigravity-desktop`, `antigravity-cli`, `antigravity-ide`, `agy`, `google-antigravity`) | `~/.gemini/config/mcp_config.json` | JSON `mcpServers` |
| Gemini CLI | `gemini-cli` (`gemini`) | `~/.gemini/settings.json` | JSON `mcpServers` |
| Qwen Code | `qwen-code` (`qwen`) | `~/.qwen/settings.json` | JSON `mcpServers` |
| VS Code / GitHub Copilot | `vscode-copilot` (`vscode`, `copilot`, `github-copilot`) | `~/.copilot/mcp-config.json` | JSON `mcpServers` (`type: "stdio"`) |
| Cline | `cline` | `~/.cline/data/settings/cline_mcp_settings.json` | JSON `mcpServers` |
| Kilo Code | `kilo-code` (`kilo`) | `~/.config/kilo/kilo.jsonc` | JSON5 `mcp.snapback` (`type: "local"`, `command: [..]`) |
| Zed | `zed` | Windows: `%APPDATA%\Zed\settings.json` · Unix: `~/.config/zed/settings.json` | JSON `context_servers.snapback` |
| LM Studio | `lm-studio` (`lmstudio`) | `~/.lmstudio/mcp.json` | JSON `mcpServers` (`type: "stdio"`) |
| Kiro | `kiro` | `~/.kiro/settings/mcp.json` | JSON `mcpServers` |
| Factory Droid | `factory-droid` (`factory`, `droid`) | `~/.factory/mcp.json` | JSON `mcpServers` |
| Goose | `goose` | Windows: `%APPDATA%\Block\goose\config\config.yaml` · Unix: `~/.config/goose/config.yaml` | YAML `extensions.snapback` |

The paths above follow the user's home directory (`~` / `%USERPROFILE%`) and platform config folders; on Windows `%APPDATA%` is used for Claude Desktop, Zed, and Goose. `snapback mcp-config` (without `--client`) only lists clients whose config file already exists; `--client <id>` selects one client explicitly (and may still create a new file during `--install`).

## Claude Desktop

Windows (`%APPDATA%\Claude\claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "snapback": {
      "command": "C:\\Program Files\\Snapback\\snapback.exe",
      "args": ["mcp"]
    }
  }
}
```

macOS (`~/Library/Application Support/Claude/claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "snapback": {
      "command": "/Applications/Snapback.app/Contents/MacOS/snapback",
      "args": ["mcp"]
    }
  }
}
```

Linux (`~/.config/Claude/claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "snapback": {
      "command": "/usr/local/bin/snapback",
      "args": ["mcp"]
    }
  }
}
```

If there are already other entries in `mcpServers`, add `"snapback"` as a new key inside the same object; do not remove existing entries.

## Claude Code

The easiest way is through the Claude Code CLI (user scope):

```bash
claude mcp add --scope user snapback -- snapback mcp
```

Or manually in `~/.claude.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

For per-project scope, store the same shape in `.mcp.json` at the project root.

## OpenCode

`~/.config/opencode/opencode.json` (on Windows: `C:\Users\<name>\.config\opencode\opencode.json`):

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "snapback": {
      "type": "local",
      "command": ["snapback", "mcp"],
      "enabled": true
    }
  }
}
```

If `snapback` is not on `PATH`, write the absolute path as the first element of the `command` array, e.g. `["C:\\Program Files\\Snapback\\snapback.exe", "mcp"]`.

## Cursor

`~/.cursor/mcp.json` (global) or `.cursor/mcp.json` inside the project:

```json
{
  "mcpServers": {
    "snapback": {
      "type": "stdio",
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Windsurf

`~/.codeium/windsurf/mcp_config.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Codex / ChatGPT Desktop

`~/.codex/config.toml` — add the following block at the end of the file (no other lines need changing). The same format is used by Codex CLI, Codex Desktop, and ChatGPT Desktop:

```toml
[mcp_servers.snapback]
command = "snapback"
args = ["mcp"]
```

On Windows, escape backslashes inside TOML strings:

```toml
[mcp_servers.snapback]
command = "C:\\Program Files\\Snapback\\snapback.exe"
args = ["mcp"]
```

## Hermes Agent

`~/.hermes/config.yaml` — the helper adds the following block under `mcp_servers:` (creating a new section if none exists, without changing other keys):

```yaml
mcp_servers:
  snapback:
    command: "snapback"
    args: ["mcp"]
```

For an absolute path on Windows, write `command: "C:\\Program Files\\Snapback\\snapback.exe"`.

## OpenClaw

`~/.openclaw/openclaw.json` (JSON5/JSONC, comments and trailing commas supported):

```json5
{
  "mcp": {
    "servers": {
      "snapback": {
        "command": "snapback",
        "args": ["mcp"],
        "env": {},
        "enabled": true
      }
    }
  }
}
```

The helper only adds `mcp.servers.snapback` and preserves other `mcp.servers` contents as well as other keys such as `gateway`.

## Google Antigravity (Desktop / CLI / IDE)

Antigravity App (Desktop), Antigravity IDE, and Antigravity CLI (`agy`) share one global MCP configuration at `~/.gemini/config/mcp_config.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

On Windows: `C:\Users\<name>\.gemini\config\mcp_config.json`. The helper uses the ID `antigravity` (aliases `antigravity-desktop`, `antigravity-cli`, `antigravity-ide`, `agy`) and writes the `mcpServers.snapback` entry without removing other servers. You can also open this file from the Antigravity UI via **MCP Servers** → **Copy Config File Path** / **View raw config**. After changing the file, restart Antigravity or reconnect the server from the MCP panel.

## Gemini CLI

`~/.gemini/settings.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Qwen Code

`~/.qwen/settings.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## VS Code / GitHub Copilot

`~/.copilot/mcp-config.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "type": "stdio",
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Cline

`~/.cline/data/settings/cline_mcp_settings.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Kilo Code

`~/.config/kilo/kilo.jsonc`:

```jsonc
{
  "mcp": {
    "snapback": {
      "type": "local",
      "command": ["snapback", "mcp"],
      "enabled": true
    }
  }
}
```

## Zed

Windows: `%APPDATA%\Zed\settings.json`; Unix: `~/.config/zed/settings.json`:

```json
{
  "context_servers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"],
      "env": {}
    }
  }
}
```

## LM Studio

`~/.lmstudio/mcp.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "type": "stdio",
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Kiro

`~/.kiro/settings/mcp.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Factory Droid

`~/.factory/mcp.json`:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "snapback",
      "args": ["mcp"]
    }
  }
}
```

## Goose

Windows: `%APPDATA%\Block\goose\config\config.yaml`; Unix: `~/.config/goose/config.yaml` — the helper adds the following block under `extensions:` (creating a new section if none exists):

```yaml
extensions:
  snapback:
    name: snapback
    type: stdio
    cmd: "snapback"
    args: ["mcp"]
    enabled: true
    envs: {}
```

## Other agents that use the standard `mcpServers` format

Many other MCP clients (e.g. Roo Code, Jan, LibreChat, or custom wrappers) use the same JSON shape as Claude Desktop:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "/absolute/path/to/snapback",
      "args": ["mcp"]
    }
  }
}
```

## Available tools

| Tool | Required arguments | Optional arguments | Purpose |
|---|---|---|---|
| `snapback_checkpoint` | `project_path` | `reason` | Save a snapshot with a human-language summary; `reason` is stored as the label. The snapshot records the Git branch and HEAD at that time. |
| `snapback_begin_run` | `project_path`, `actor`, `task_summary` | `parent_run_id` | Start a session/subagent for **one task** (not once per connection); returns a `run_id` for `end_run` or selective undo. |
| `snapback_end_run` | `run_id` | — | End the session right after the task finishes; the final snapshot and touched files are computed. |
| `snapback_list` | `project_path` | `limit` (1–200, default 20) | List recent snapshots with their summaries and labels. Read-only; never registers or watches the project. |
| `snapback_runs` | `project_path` | `limit` (1–100, default 20) | List sessions/runs (actor, time, task, active/ended, touched files; output capped at 30 files per session). Read-only. |
| `snapback_diff` | `project_path`, `snapshot_id` | `max_files` (1–50, default 12), `max_lines` (1–400, default 80) | File list + line diff of one snapshot versus its predecessor; output is capped. Read-only. |
| `snapback_status` | `project_path` | — | Project status: registered or not, watcher, hidden-folder watching, snapshot count, latest summary, active runs, and Git branch/status. Read-only; never registers or watches the project. |
| `snapback_restore` | `project_path` | `snapshot_id`, `scope`, `force_overwrite_conflicts`, `ignore_active_edits`, `switch_branch`, `ignore_branch_mismatch`, `files` (only for `undo_run`) | Restore the full project, selected files, or undo one session/subagent. Destructive: show the file list and ask the user to confirm first. |

MCP annotations: `snapback_list`, `snapback_runs`, `snapback_diff`, and `snapback_status` carry `readOnlyHint: true`, `idempotentHint: true`, and have no side effects (they never register or watch a project). `snapback_restore` carries `destructiveHint: true`; `snapback_checkpoint`, `snapback_begin_run`, and `snapback_end_run` are not read-only. Every tool uses `openWorldHint: false`.

Run discipline and `undo_run`:

- Call `snapback_begin_run` before starting file edits for each task and `snapback_end_run` right after that task finishes — not once per connection. Keep the `run_id`; if it is lost after a new chat or context compaction, recover it with `snapback_runs` (actor, time, task, touched files).
- `undo_run` reverts **all** file changes from the run's baseline snapshot to its final snapshot, including manual user edits made in that time window, not only AI edits.
- Before calling `snapback_restore`, show the list of files that will be restored or deleted (from `snapback_runs` or `snapback_diff`) and ask the user to confirm.

Per-connection auto-run (optional, off by default):

- Set `SNAPBACK_MCP_AUTO_RUN=1` (`true`, `yes`, `on` also accepted) so `snapback mcp` opens a run on `initialize` (actor `mcp:<client>`, summary `Sesi MCP otomatis (<client>)`) and closes it when the connection ends/EOF. Every change during the connection, including manual edits, belongs to that run.
- Each auto-run holds a per-run lock file under `<data_dir>/run/auto-runs/`. If an MCP process is killed hard so its run never closes, the next auto-run startup for the same project only closes stale auto-runs whose owner is dead (the OS released its lock) before opening a new one. Auto-runs owned by another live MCP process and manual runs are left untouched.
- Because auto-run wraps the whole connection, do not combine it with per-task `begin_run`/`end_run` on the same client; pick one. It is off by default so agents use a run per task.

`scope` shapes:

```json
{ "type": "full_project" }
{ "type": "only_files", "rel_paths": ["src/App.tsx", "src/styles.css"] }
{ "type": "undo_run", "run_id": "<run_id from snapback_begin_run>" }
```

`snapshot_id` is required for `full_project` and `only_files`, and ignored for `undo_run`.

Conflict and branch handling:

- If a restore produces a conflict, the tool returns `isError: true` with `status: "conflict"` and an explanation of the next steps (retry with `force_overwrite_conflicts: true` or choose `only_files`).
- If an agent is detected still writing, the tool returns `isError: true` with `status: "active_edit_warning"`; retry after writing finishes or with `ignore_active_edits: true`.
- If the snapshot's Git branch differs from the active branch, the restore is **not** performed and the tool returns `isError: true` with `status: "branch_mismatch"`, `current_branch`, `snapshot_branch`, and `can_switch`. Call again with `ignore_branch_mismatch: true` to restore files only without switching branches, or `switch_branch: true` to switch to the snapshot branch first (when `can_switch: true`) and then restore.

## Quick check

Test the MCP server directly from a terminal (on Windows you can use PowerShell):

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"manual","version":"1.0"}}}' '{"jsonrpc":"2.0","method":"notifications/initialized"}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | snapback mcp
```

Correct output contains only two JSON-RPC lines: the `initialize` result (id 1) and the `tools` list (id 2). You can also check the config plan without writing using `snapback mcp-config --client antigravity --json` or `snapback mcp-config --client hermes --json`.
