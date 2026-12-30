<p align="right"><strong>English</strong> · <a href="README.md">Bahasa Indonesia</a></p>

<p align="center">
  <img src="docs/assets/snapback-banner.png" alt="Snapback — A time machine for your project folder" width="100%">
</p>

A local-first time machine for vibe coding & multi-agent AI. Snapback watches your project folder, stores compressed snapshots outside the project folder, and lets you restore the project to any safe point — completely, only for specific files, or by undoing just one subagent's changes.

Everything runs 100% locally and offline: no cloud, no API keys, no LLM. Change summaries are written in plain language by a deterministic generator (`snapback-core::summary`).

**Install the CLI via npm** (Windows, Linux x64, macOS; requires Node.js 18+):

```bash
npm install -g @yuwanch3/snapback
cd your-project
snapback
```

To update the CLI, close the Snapback desktop app and any AI apps using Snapback, then run:

```bash
snapback daemon --stop
npm install -g @yuwanch3/snapback@latest
```

Linux requires glibc 2.34+ (x64).

**Download ready-to-use builds** for Windows, Linux, and macOS from the [Releases](https://github.com/yuwanch3/Snapback/releases) tab — CLI zip/tar.gz archives for those not using Node, plus desktop app installers.

<p align="center">
  <img src="docs/assets/Snapback-panel.png" alt="Snapback desktop app: snapshot timeline, changed files list, and diff view" width="100%">
</p>

## Features

<p align="center">
  <img src="docs/assets/MCP-feature.png" alt="Connect AI dialog listing MCP client configs" width="360">
</p>

- **Passive watcher** — `snapbackd` batches bursts of edits into one complete snapshot (2.5 s quiet period, 10 s max wait).
- **Watch hidden folders (optional, off by default)** — per project you can enable watching dot-prefixed files and folders (`.github`, `.vscode`, `.env`, `.git`, etc.) via `snapback watch --hidden`, the **"Hidden folders"** button in the desktop toolbar, or the **Settings** menu. When enabled, `.snapback` and `.snapback-trash` are still never tracked, and `node_modules`, `target`, `dist`, `build`, `__pycache__` remain ignored. `.git` contents may be recorded for observation, but restore always skips paths inside `.git` so the repository stays intact.
- **Refresh watching** — `snapback watch --refresh` (the **Refresh** button in the desktop toolbar/project menu) reinstalls the watcher, captures missed changes, compares Git branch status, and records branch changes (switch/create/delete) that happened while not watching as `source: git` timeline events.
- **Deduplicated snapshots** — blobs are stored per project with blake3 + zstd, written atomically, outside the project folder.
- **Plain-language summaries** — e.g. *"Changed 2 UI files, added 1 new file, and updated the library list."*
- **Safe restore** — always creates a *safety snapshot* first, moves deleted files to internal trash, and never deletes files that were never tracked (`.env`, `.gitignore`d files, etc.).
- **Three restore scopes** — `FullProject`, `OnlyFiles { rel_paths }`, `UndoRun { run_id }`.
- **Per-subagent undo** — detects conflicts if a file changed again after the run ended (exit 2), can be forced with `--force`; partial file undo via `--run <id> --files ...`.
- **Git branches & event timeline** — every snapshot records the Git branch and commit. Snapshots created on another branch trigger a warning on restore (exit 4) and never switch branches silently; choose to restore files only (`--ignore-branch`) or switch first (`--switch-branch`). Branches can be viewed, created, switched, and safely deleted via the CLI (`snapback branch ...`) or the Branch dialog in the desktop app, using the installed `git` CLI. Branch-only actions (without file changes), including from agents outside Snapback, are recorded as timeline events.
- **Trash & permanent delete** — `snapback delete <id>` moves a checkpoint to recoverable trash (`snapback trash list|restore|purge`); permanent deletion always requires `--yes`. The desktop app has a **Trash** tab with restore and permanent delete actions plus confirmation.
- **Project management** — `snapback project remove` removes a project from Snapback without ever touching or deleting project files on disk. By default it goes to project trash and can be restored (`snapback project restore`); `--permanent --yes` clears all project history and blobs inside Snapback only.
- **Active agent warning** — restore is refused (exit 3) if there has been write activity in the last 3 seconds, unless `--ignore-active`.
- **Wrapper & hooks** — `snapback run -- <agent>` propagates `SNAPBACK_SESSION_ID`; `snapback hook --event subagent-start|subagent-end` records the run/subagent hierarchy.
- **MCP server** - `snapback mcp` over stdio JSON-RPC 2.0, all logs to `stderr`. Eight tools: checkpoint, begin/end run, list, runs, diff, status, restore; read tools are annotated read-only, restore is destructive, and diff/file-list output is capped.
- **MCP config helper** — `snapback mcp-config` supports 19 clients: Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex / ChatGPT Desktop, Hermes Agent, OpenClaw, Google Antigravity (Desktop / CLI / IDE), Gemini CLI, Qwen Code, VS Code / GitHub Copilot, Cline, Kilo Code, Zed, LM Studio, Kiro, Factory Droid, and Goose. The helper detects per-platform config locations, merges JSON/JSON5/TOML/YAML without removing existing content, and always makes a backup.
- **MCP auto-activation** - as soon as an MCP client connects, `snapback mcp` starts the background daemon and begins watching the project folder in use. Disable with `SNAPBACK_MCP_AUTO_ACTIVATE=0` (or `false|no|off`). Risky folders (drive roots, home directory, system folders) are never auto-watched. Optional per-connection session auto-run via `SNAPBACK_MCP_AUTO_RUN=1` (off by default), with stale auto-run cleanup when an MCP process is killed hard.
- **GC & retention** — removes unlabeled snapshots older than 30 days or when the 2 GB/project budget is exceeded; labeled snapshots, **pinned** snapshots (star), and the latest snapshot are always kept; orphaned blobs and old trash are cleaned up.
- **Tauri v2 desktop app** — toolbar with project picker (including restoring projects removed from Snapback and a remove-project menu), Git branch button, watch status, **Refresh** and **Hidden folders** buttons, **"Create restore point"**, **"Connect AI"** (19 clients), and **"Settings"**; timeline sidebar with **All / Saved / Trash** tabs, collapsible day groups, and custom named time-range separators (stored per project in `localStorage`, empty names use the default label for the language); detail panel with **Changed files** and **Agent sessions** tabs (full restore, per file, or undo a session/subagent) plus move-to-trash actions; colored diff; conflict, active-agent, branch-mismatch (files only or switch branch), permanent-delete confirmation, restore result + copy AI message, rename, branch, and MCP helper dialogs; light/dark/system theme and Indonesian/English language.
- **Tray & autostart** - closing the desktop window hides it to the tray (the process keeps running and the watcher stays active); the app also starts hidden at sign-in by default (can be disabled in **Settings** without being overwritten on the next launch).
- **Support the developer** - a small link in the desktop status bar and a row in the main CLI menu; no popups, reminders, or automatic prompts.

## Repository structure

```
snapback/
├── Cargo.toml                     # Rust workspace
├── crates/
│   ├── snapback-protocol/         # IPC request/response types + events
│   ├── snapback-core/             # storage, db, summary, watcher, restore, gc, config
│   ├── snapback-daemon/           # snapbackd: IPC server, per-project state, client auto-spawn
│   └── snapback-cli/              # snapback: CLI, `mcp`, `mcp-config`
├── apps/desktop/                  # Tauri v2 + React + TypeScript + Tailwind
│   └── src-tauri/                 # Tauri Rust shell (tray, IPC bridge, MCP helper)
├── docs/
│   ├── mcp-configs.md             # MCP client config examples + tool reference
│   ├── mcp-configs.en.md          # English version
│   ├── release-signing.md         # code signing & release guide
│   └── release-signing.en.md      # English version
├── scripts/
│   ├── e2e-cli.ps1                # CLI + daemon end-to-end tests (Windows PowerShell)
│   └── gen-icons.ps1              # desktop app icon generator
└── session-snapback.json          # OpenCode session export archive (not used at runtime)
```

## Prerequisites

- Rust stable (edition 2021). On the development machine: `rustc 1.100.1`, target `x86_64-pc-windows-gnu`.
- Node.js 20+ and npm (for the desktop app; the npm CLI requires Node.js 18+).
- Windows: MSVC **or** GNU toolchain. Builds in this repo are verified with WinLibs MinGW-w64 (gcc 16.2.0) + target `x86_64-pc-windows-gnu`:

  ```powershell
  $env:PATH = "C:\tools\winlibs\mingw64\bin;$env:PATH"
  cargo +stable-x86_64-pc-windows-gnu build --workspace
  ```

- Linux/macOS: `cargo build --workspace` (requires `pkg-config`, no `libsqlite3` needed because `rusqlite` uses the `bundled` feature). For the Linux desktop app also install `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `patchelf`.

## Build

```bash
cargo build --workspace              # debug: target/debug/snapback(.exe) + snapbackd(.exe)
cargo build --workspace --release    # release: target/release/...
```

`snapback` can work on its own: if `snapbackd` is not running, the CLI/daemon client starts it automatically in the background (looking for `snapbackd` next to the `snapback` binary, then the single-binary mode `snapback daemon`). A separate `snapbackd` binary is also available.

## Interactive menu

Run `snapback` without a subcommand in a terminal to open the menu. From there, you can choose a folder, start watching it, create and restore checkpoints, manage projects, or install MCP configuration for AI apps.

<p align="center">
  <img src="docs/assets/cli-menu.png" alt="Snapback's main menu in a terminal: watch a folder, connect AI, run a command, and settings" width="480">
</p>

- **Navigation:** Use `↑`/`↓` or `k`/`j` to select, `Enter` to open, `Esc` to go back, and `q` to quit when not typing. Use `/` to search in lists that support it.
- **New folders:** Opening the menu does not register a folder. Choose **Watch this folder** to start watching. If there are no snapshots yet, Snapback creates a checkpoint named **Titik awal**. Watching continues after the menu closes.
- **CLI commands:** The **Command list** copies your selection into the **Run command** prompt so you can review it before running it. **Settings** saves your language and theme preferences.
- **Support the developer:** the **Support the developer** row (ID: **Dukung developer**) sits in the main menu directly above **Quit**, after **Settings**, in muted text; when selected it uses the same highlight as other items. Selecting it tries to open the default browser without a shell, then always shows a screen with a thank-you message and the address (so it can be copied on servers/SSH). The text follows the menu language, and `Esc` returns to the main menu.

Scripts can still call subcommands directly. Without a subcommand, Snapback prints help and exits with code `2` if either stdin or stdout is not a terminal, or if `--json` is set.

## Quick start (CLI)

```bash
cd ~/your-project
snapback watch                                   # start watching this folder
snapback watch --hidden                          # also watch hidden folders (e.g. .github, .git)
snapback watch --no-hidden                       # turn hidden-folder watching off again
snapback watch --refresh                         # reinstall watcher + capture missed changes/branches
snapback unwatch                                 # stop watching this project
snapback list                                    # list snapshots (newest first)
snapback diff 2                                  # line diff for snapshot #2
snapback pin 3                                   # pin permanently (won't be removed by GC)
snapback unpin 3                                 # unpin
snapback label 3 "Archive before redesign"       # set / change an old snapshot's label
snapback label 3 --clear                         # clear the label

# edit files / run agents ...
snapback checkpoint --reason "Before refactor"   # manual checkpoint (any free-form label)

snapback restore 1                               # restore the whole project to snapshot #1
snapback restore 1 --files src/app.txt           # only specific files
snapback restore 1 --ignore-active               # skip the active-agent warning
snapback restore 1 --switch-branch               # switch to the snapshot's branch and restore
snapback restore 1 --ignore-branch               # restore files only even on a different branch

snapback delete 2                                # move checkpoint #2 to trash (recoverable)
snapback trash list                              # list trashed checkpoints
snapback trash restore 2                         # restore checkpoint #2 from trash
snapback trash purge 2 --yes                     # permanently delete checkpoint #2
snapback delete 2 --permanent --yes              # delete permanently, bypassing trash

snapback branch list                             # list local branches + the active branch
snapback branch create feature/login --switch    # create a new branch and switch to it
snapback branch switch main                      # switch branches through the git CLI
snapback branch delete feature/login             # safe delete (only merged branches)
snapback branch events                           # branch action history on the timeline

snapback project list --include-trash            # active projects + those in Snapback trash
snapback project remove                          # remove the project from Snapback (recoverable)
snapback project restore                         # restore a project removed from Snapback
snapback project remove --permanent --yes        # delete project history in Snapback (project folder stays safe)

# wrap any agent; stdin/stdout/stderr pass through unchanged
snapback run -- opencode
snapback run -- codex
SNAPBACK_SESSION_ID=<id> snapback run -- claude   # or use an existing session ID

snapback runs                                    # list runs / subagents
snapback restore --run <run_id>                  # undo one run's changes
snapback restore --run <run_id> --force          # overwrite even if there is a conflict
snapback restore --run <run_id> --files src/a.ts # undo only some files from that run

snapback gc                                      # clean up old snapshots + orphaned blobs
snapback status                                  # daemon status + registered projects
snapback daemon --stop                           # stop the daemon (for updates/uninstall)
```

All commands accept `--json` (global) for machine output. `snapback watch`, `checkpoint`, `pin`, `unpin`, `label`, `list`, `diff`, `restore`, `run`, `hook`, `runs`, `gc`, `status`, `delete`, `trash`, `branch`, `project remove/restore`, and `mcp-config` accept `--path`/`--root` when run outside the project folder.

### `restore` exit codes

| Code | Meaning |
|---|---|
| `0` | Success (or nothing needed changing) |
| `1` | General / validation error |
| `2` | Conflict: a file changed again after the run/subagent finished. Retry with `--force` or choose specific files |
| `3` | Active-agent warning: an agent wrote within the last ≤ 3 s. Retry with `--ignore-active` |
| `4` | Snapshot branch differs from the active branch. Restore was not performed; retry with `--ignore-branch` (files only) or `--switch-branch` (switch branch first) |

When `restore` succeeds, the output includes a `[Snapback] ...` line with a summary ready to paste into an AI chat so the agent's context is back in sync with what's on disk.

### Subagent hooks

```bash
RUN_ID=$(snapback hook --event subagent-start --actor opencode/helper --task "Tidy up the API")
# ... subagent works ...
snapback hook --event subagent-end --run-id "$RUN_ID"
```

`hook subagent-start` prints `RUN_ID` to stdout (use `--parent-run` to record the hierarchy); `hook subagent-end` without `--run-id` uses `SNAPBACK_RUN_ID` then `SNAPBACK_SESSION_ID` from the environment. `snapback run` sets both variables to the run ID for the agent process and all of its child processes.

## MCP server

```bash
snapback mcp                 # stdio JSON-RPC 2.0 server (1 JSON message per line)
snapback mcp-config          # preview detected client configs
snapback mcp-config --client claude-code --install
snapback mcp-config --install   # every detected config
```

Tools exposed: `snapback_checkpoint`, `snapback_begin_run`, `snapback_end_run`, `snapback_list`, `snapback_runs`, `snapback_diff`, `snapback_status`, `snapback_restore`. The `scope` shape is `{"type":"full_project"}`, `{"type":"only_files","rel_paths":[...]}`, `{"type":"undo_run","run_id":"..."}`. `snapback_restore` accepts optional `switch_branch`, `ignore_branch_mismatch`, and `files` (for `undo_run`); when the snapshot branch differs, the tool returns `isError: true` with status `branch_mismatch` and guidance for the next choice.

`snapback_list`, `snapback_runs`, `snapback_diff`, and `snapback_status` carry `readOnlyHint: true` and have no side effects (they never register or watch a project); `snapback_restore` carries `destructiveHint: true`. Diff output and file lists in `runs` are capped to stay context-friendly. The MCP instructions tell agents to call `begin_run`/`end_run` per task (not per connection), explain that `undo_run` covers all changes during the run including manual edits, and require showing the file list and asking the user to confirm before restoring.

When an MCP client connects, the server auto-activates Snapback: it ensures `snapbackd` is running and then watches the active project folder in the background. Disable with `SNAPBACK_MCP_AUTO_ACTIVATE=0` (`false`, `no`, `off` also accepted). Drive roots, the home directory, and system folders are never auto-watched. Per-connection auto-run is opt-in via `SNAPBACK_MCP_AUTO_RUN=1`: `snapback mcp` opens one run on `initialize` and closes it on EOF, and reaps stale unclosed auto-runs (marked `Sesi MCP otomatis`) left behind when a previous process was killed. Off by default.

`stdout` rule: only JSON-RPC frames. All logs (`tracing`) and errors go to `stderr`. The `mcp-config` helper supports 19 clients — Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex / ChatGPT Desktop (`~/.codex/config.toml`), Hermes Agent, OpenClaw, Google Antigravity Desktop / CLI / IDE (`~/.gemini/config/mcp_config.json`), Gemini CLI, Qwen Code, VS Code / GitHub Copilot, Cline, Kilo Code, Zed, LM Studio, Kiro, Factory Droid, and Goose — with JSON/JSON5/TOML/YAML merge, `*.snapback-backup-YYYYMMDD-HHMMSS` backups, and idempotency. Full examples for each client are in [`docs/mcp-configs.en.md`](docs/mcp-configs.en.md). Preview statuses: `akan_ditambahkan` (entry not present yet), `akan_diperbarui` (existing Snapback entry differs, e.g. old binary path), `sudah_terpasang` (already installed).

## How it works in brief

```
snapback (CLI / MCP / Desktop)  ──local IPC──▶  snapbackd  ──▶  SQLite + blob store
                                                    │
                                                    └── notify watcher per project
```

- **IPC**: Named Pipe `snapbackd-<user>` on Windows; Unix domain socket `<data_dir>/run/<endpoint>.sock` on Unix. Messages are a single JSON line (`DaemonRequest` → `DaemonResponse`, `PROTOCOL_VERSION = 2`). Event streaming uses the `SubscribeEvents { root_path }` request (events: `snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `branch_event_created`, `branch_status_changed`, `snapshot_removed`, `watcher_error`, `projects_changed`).
- **Single instance**: `snapbackd` takes the `<data_dir>/run/daemon.lock` lock and writes `daemon.pid`; stale Unix sockets are cleaned up automatically on start.
- **Watcher**: ignores hidden files/folders by default (including `.git`, `.env`, `.github`) and hard-ignores `node_modules`, `target`, `dist`, `build`, `__pycache__`, `.snapback`; respects `.gitignore`; skips files > 15 MB; does not follow symlinks. When the per-project **watch hidden folders** option is enabled (`watch --hidden`), dot-prefixed files/folders are scanned too, `.snapback`/`.snapback-trash` are still never tracked, and non-hidden hard ignores still apply. Restore never writes or deletes paths inside `.git` (those paths are reported in `skipped_files`), so the Git repo stays intact.
- **Refresh watching**: `watch --refresh` stops the project's watcher (if any), reinstalls it with the stored hidden-folder preference, immediately captures missed changes (`source: watcher`), then compares the previous branch observation with the current Git status and records missed branch events (`source: git`). `unwatch` stops the watcher but keeps the branch baseline so a later refresh can still detect branch actions made while not watching.
- **Snapshot**: the `snapshot_files` manifest records `rel_path`, `blob_hash`, `size_bytes`, `is_executable`; the `snapshots` table has `label` (manual note), `pinned` (kept permanently), `git_branch`, `git_head`, and `deleted_at` (trash) columns. Changes are computed relative to the previous snapshot on `list`/`diff`.
- **Git branch**: the integration wraps the installed `git` CLI (`git switch`, `git switch -c`, `git branch`, `git branch -d`), never writing `.git` directly and never using `--force`/`-D`. Branches can only be managed when the project root equals the repo root; projects in a repo subfolder are read-only. A lightweight daemon poll (~800 ms) records branch-only actions as `BranchEvent` (the initial baseline produces no events).
- **Restore**: a per-project `paused` flag prevents feedback loops; files added after the target are moved to `<data_dir>/trash/<project_id>/<timestamp>/<rel_path>` (not deleted); files locked by an editor are retried 3× with 100 ms delays; executable mode is restored on Unix. When the snapshot's `git_branch` differs from the active branch, the daemon returns `BranchMismatch` without touching files; clients can continue with files only (`ignore_branch_mismatch`) or request a branch switch (`switch_branch`, which first creates a safety snapshot + branch event).
- **UndoRun**: touched files = the difference between the run's `snap_before` and `snap_after`; current disk hashes are compared against `snap_after` to detect conflicts; `filter_rel_paths` narrows the undo to a subset of files.
- **Trash & purge**: `delete` sets `deleted_at` and keeps blobs so the snapshot can be restored; `purge` removes the snapshot (active or trashed) along with orphaned blobs after references are released. Permanent project removal only deletes Snapback history/blobs for that project; the project folder on disk is never deleted.
- **GC**: default retention is 30 days and a 2 GB/project budget; labeled snapshots (non-safety), **pinned** snapshots (`pinned`), and the latest snapshot are always kept; orphaned blobs and trash folders older than retention are removed. The daemon runs periodic auto-GC (`auto_gc: true`, every 3600 s).

## Automated releases (GitHub Actions)

- **CI** (`.github/workflows/ci.yml`): on every push to `main`/PR — `cargo test --workspace` + `npm run build` on Ubuntu, and E2E `scripts/e2e-cli.ps1` on Windows.
- **Release** (`.github/workflows/release.yml`): triggered by `v*` tags (or manually via *Run workflow*). Build matrix:

  | Platform | Runner | Target | Desktop bundle | CLI |
  |---|---|---|---|---|
  | Windows x64 | `windows-latest` | `x86_64-pc-windows-msvc` | NSIS installer | `snapback-cli-windows-x64.zip` |
  | Windows ARM64 | `windows-11-arm` | `aarch64-pc-windows-msvc` | NSIS installer | `snapback-cli-windows-arm64.zip` |
  | Linux x64 | `ubuntu-22.04` | `x86_64-unknown-linux-gnu` | `.deb`, `.AppImage` | `snapback-cli-linux-x64.tar.gz` |
  | macOS arm64 | `macos-15-intel` (cross-compile) | `aarch64-apple-darwin` | `.dmg` | `snapback-cli-macos-arm64.tar.gz` |
  | macOS x64 | `macos-15-intel` | `x86_64-apple-darwin` | `.dmg` | `snapback-cli-macos-x64.tar.gz` |

  All assets are uploaded to the **Releases** tab for that tag, along with `SHA256SUMS.txt`. The Windows installer (NSIS) uses the Snapback app icon for both the setup and uninstaller files (`bundle.windows.nsis.installerIcon` and `uninstallerIcon` in `apps/desktop/src-tauri/tauri.conf.json`).

  **Code signing is optional** and enabled by repository secrets (without secrets, artifacts are still built and published unsigned with `::warning::` warnings):
  - Windows (x64 & ARM64): `WINDOWS_CERTIFICATE` (base64 PFX), `WINDOWS_CERTIFICATE_PASSWORD`, optional `WINDOWS_TIMESTAMP_URL` → Authenticode + timestamp, verified with `Get-AuthenticodeSignature`.
  - macOS (arm64 & x64): `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, optional `APPLE_SIGNING_IDENTITY` / `KEYCHAIN_PASSWORD` → `codesign`; notarization + stapling when either `APPLE_ID` + `APPLE_PASSWORD` + `APPLE_TEAM_ID` or `APPLE_API_KEY` + `APPLE_API_ISSUER` + `APPLE_API_KEY_P8` is set.
  - All platforms: `GPG_PRIVATE_KEY` (+ optional `GPG_PASSPHRASE`, `GPG_KEY_ID`) → detached `.asc` signatures for every asset and `SHA256SUMS.txt`, plus `SNAPBACK_GPG_PUBLIC_KEY.asc`.

  Setup instructions for the secrets, encoding commands, verification, and behavior when secrets are missing are in [`docs/release-signing.en.md`](docs/release-signing.en.md). Without `WINDOWS_CERTIFICATE`, the Windows installer status is `NotSigned` and SmartScreen may show an *Unknown publisher* warning; without `APPLE_CERTIFICATE` + notarization, macOS Gatekeeper may block the app. Linux (`.deb`/`.AppImage`) needs no OS signing and is sufficiently verified with `SHA256SUMS.txt` (optional GPG `.asc`).

- **npm** (`.github/workflows/npm.yml`): run manually after the GitHub release finishes to publish `@yuwanch3/snapback` and its five platform binary packages via Trusted Publishing (OIDC).

To create a release: `git tag v0.6.3 && git push origin v0.6.3`.

## Data locations & configuration

Default data dir (outside the project folder):

| OS | Location |
|---|---|
| Windows | `%APPDATA%\snapback\Snapback\data` (follows `directories::ProjectDirs`) |
| macOS | `~/Library/Application Support/dev.snapback.Snapback` |
| Linux | `~/.local/share/snapback` (follows `XDG_DATA_HOME`) |

Data dir contents:

```
<data_dir>/
├── snapback.db                 # SQLite (projects, snapshots, snapshot_files, agent_runs, branch_events)
├── config.json                 # optional: EngineConfig (created manually)
├── projects/<project_id>/blobs/<2 hex>/<blake3>   # zstd blob
├── trash/<project_id>/<timestamp>/<rel_path>      # files deleted during restore
└── run/daemon.lock, daemon.pid, <endpoint>.sock
```

Snapshots deleted to trash keep their manifest and blobs until purged or cleaned up by GC; projects removed from Snapback are flagged in the database (the project folder is not deleted).

`config.json` (all keys optional, defaults below):

```json
{
  "quiet_period_ms": 2500,
  "max_wait_ms": 10000,
  "active_edit_window_ms": 3000,
  "restore_pause_ms": 300,
  "max_file_size_bytes": 15728640,
  "zstd_level": 3,
  "retention_days": 30,
  "max_project_bytes": 2147483648,
  "gc_interval_secs": 3600,
  "auto_gc": true,
  "restore_retries": 3,
  "restore_retry_delay_ms": 100
}
```

Recognized environment variables:

| Variable | Purpose |
|---|---|
| `SNAPBACK_DATA_DIR` | Override the data dir (also used by the auto-spawned daemon) |
| `SNAPBACK_IPC_NAME` | Override the IPC endpoint name (named pipe / socket file name) |
| `SNAPBACK_DAEMON_BIN` | Path to the daemon binary used during auto-spawn |
| `SNAPBACK_SESSION_ID` | Agent session ID for `snapback run` (if you already have a session) |
| `SNAPBACK_RUN_ID` | Active run ID for `snapback hook --event subagent-end` |
| `SNAPBACK_BIN` | Path to the `snapback` binary for the desktop app |
| `SNAPBACK_MAX_FILE_MB` | Override `max_file_size_bytes` (MB) |
| `SNAPBACK_RETENTION_DAYS` | Override `retention_days` |
| `SNAPBACK_MAX_PROJECT_MB` | Override `max_project_bytes` (MB) |
| `SNAPBACK_MCP_CONFIG_ROOT` | Alternative root folder for MCP config detection (used by tests) |
| `SNAPBACK_MCP_COMMAND` | Command written to MCP configs (default: current binary path) |
| `SNAPBACK_MCP_AUTO_ACTIVATE` | `0` / `false` / `no` / `off` disables daemon auto-activation + watching when an MCP client connects |
| `SNAPBACK_MCP_AUTO_RUN` | `1` / `true` / `yes` / `on` enables per-connection MCP auto-run (off by default; opens a run on `initialize`, closes on EOF, reaps stale auto-runs) |
| `RUST_LOG` | `tracing` log filter (e.g. `debug`); always goes to `stderr` |

## Desktop app (`apps/desktop`)

Tauri v2 + React 18 + TypeScript + Tailwind. 1280×800 window (minimum 900×640), single page with no scrolling except the snapshot list, file list, diff, and dialog contents.

- **Toolbar**: project picker (active project radio + removed-projects section with **Restore**, **Add folder**, **Stop/Copy watching**, **Remove project from Snapback…**), Git branch button (opens the branch/event dialog), **Refresh** button (refresh watching), **Hidden folders** toggle (persistent per project), **"Create restore point"**, **"Connect AI"**, and **"Settings"** buttons.
- **Status bar & support**: the bottom status bar shows a **Support the developer** (ID: **Dukung developer**) button on the right before the version (`Support the developer · Snapback 0.6.3`). It matches the version text (`text-2xs text-muted`), uses `<button type="button">` with no background or border, is reachable with Tab, and shows an underline plus `text-fg` on hover/focus. Clicking calls the argument-less Rust `open_support_page` command, which opens the default browser (Windows `rundll32 url.dll,FileProtocolHandler`, macOS `open`, Linux `xdg-open`); on failure, an error toast includes the address so it can be copied.
- **Tray & autostart**: clicking the window close button hides the app to the system tray; the daemon and watcher keep running in the background. Previously active processes resume being watched when `snapbackd` starts. The app automatically registers hidden autostart on first sign-in (enabled by default); **Settings** has an autostart toggle that respects the user's choice (not overwritten on subsequent launches).
- **Timeline sidebar**: **All / Saved / Trash** tabs, snapshots grouped by day newest first; each day group can be collapsed/expanded; users can add named time-range separators (start/end times precise to the minute; overlapping ranges are rejected) that appear as named groups and can also be collapsed; `{collapsed, ranges}` preferences are stored in `localStorage` under a per-project key (`snapback.timeline.v1.<projectKey>`); empty range names use the default label for the active language. The selected point is filled, rows above it are marked `↺ will be undone`, starred and labeled snapshots show their titles; the Trash tab shows deleted checkpoints with their deletion time; Up/Down arrow navigation.
- **Detail panel**: header (title, time, source, Git branch + short commit, **Save** star, **Name**, **Move to trash** buttons, and **Go back to this point** / **Restore n files**), **Changed files** tab (per-line diff, binary files, mode changes, truncated diff) and **Agent sessions** tab (full, per file, or per subagent; conflicts and active-agent warnings handled via dialogs). The Trash tab has a similar view with **Recover to timeline** and **Delete permanently** buttons.
- **Dialogs**: restore result with file count + **Copy message for AI**, conflict (**Overwrite anyway**), active-agent warning, branch-mismatch warning (restore files only or switch to the snapshot branch), branch (list/create/switch/safe delete + event timeline tab), permanent checkpoint delete, remove project from Snapback (move to trash or permanent with confirmation), rename, settings (theme, language, autostart, open data folder, clear history), and **Connect AI** (MCP config status for 19 clients, view entry, install/update, plus notes on MCP tools and session auto-run).
- **Theme & language**: Light / Dark / Follow system (default follows OS, stored in `localStorage`) and Indonesian / English (default follows system language). All UI text is translated; file names, paths, labels, and diff contents are unchanged.
- **Windows installer**: the icon of `Snapback_<version>_x64-setup.exe` in File Explorer uses the app icon (`bundle.windows.nsis.installerIcon` and `uninstallerIcon` in `src-tauri/tauri.conf.json`), not the default NSIS icon.

```powershell
cd apps\desktop
npm install
npm run build            # tsc --noEmit && vite build  -> dist/
npm run tauri dev        # run the app (needs Rust + Tauri toolchain)
npm run tauri build      # bundle the installer

# sidecar: copy the snapback binary to the target-triple name before `tauri build`
Copy-Item ..\..\target\release\snapback.exe src-tauri\binaries\snapback-<target-triple>.exe
```

Sidecar file name examples on the development machine: `snapback-x86_64-pc-windows-gnu.exe` and `snapback-x86_64-pc-windows-msvc.exe` (both already exist in `apps/desktop/src-tauri/binaries/`). The Tauri Rust shell lives in a separate workspace (`[workspace]` in `apps/desktop/src-tauri/Cargo.toml`) with `snapback` as an `externalBin`; `build.rs` exports `SNAPBACK_TARGET_TRIPLE` from `TARGET`.

Tauri commands used by the frontend (`apps/desktop/src/api.ts` → `src-tauri/src/lib.rs`): `bootstrap`, `list_projects`, `ensure_project`, `watch_project`, `unwatch_project`, `refresh_watch`, `set_watch_hidden`, `list_snapshots`, `list_runs`, `snapshot_diff`, `set_snapshot_pinned`, `set_snapshot_label`, `create_checkpoint`, `restore`, `gc`, `mcp_plan`, `mcp_install`, `set_autostart`, `hide_to_tray`, `open_data_dir`, `open_support_page`, `list_branches`, `list_branch_events`, `create_branch`, `switch_branch`, `delete_branch`, `list_trashed_snapshots`, `trash_snapshot`, `restore_trashed_snapshot`, `purge_snapshot`, `remove_project`, `restore_project`. Daemon events (`snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `branch_event_created`, `branch_status_changed`, `snapshot_removed`, `watcher_error`, `projects_changed`) are forwarded to the frontend through the Tauri event `snapback://event`.

## Testing

```bash
cargo test --workspace       # 92 tests (41 CLI unit + 2 daemon --stop integration + 9 MCP integration + 3 protocol unit + 12 core unit + 24 core integration + 1 daemon shutdown integration)
cd apps/desktop && npm run build
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\e2e-cli.ps1   # CLI + daemon E2E (Windows)
```

E2E coverage (`scripts\e2e-cli.ps1`, 230 checks): watch + checkpoint, change detection, automatic watcher, list + diff, `pin` / `unpin` / `label` (including `--clear`), full restore (safety snapshot, trash, sensitive files intact), active-edit warning (exit 3), selective restore with `--files`, `run` + undo run + conflict (exit 2) + `--force`, subagent hooks + partial file undo, GC, status, and the `mcp-config` helper (detection, preview without writing, backup, merge that preserves user config, idempotency, Codex TOML, rejection of unknown clients). Plus Git branch tests (safe create/switch/delete, event timeline, external Git action detection, restore mismatch + `--ignore-branch` / `--switch-branch`), checkpoint trash (delete/trash list/restore/purge, `--permanent --yes`), project removal from Snapback (soft/permanent/restore, project files stay safe), MCP helper for Antigravity/Hermes/OpenClaw/Goose (19 clients total), and hidden folders + refresh watching (`.github`/`.git`/`.env` only with `--hidden`, `.snapback` always excluded, restore skips `.git`, `watch --refresh` picks up missed changes and records `source: git` branch events). MCP tests live in `crates/snapback-cli/tests/mcp_tests.rs`.

Latest verification results on the development machine (Windows, target `x86_64-pc-windows-gnu`):

| Check | Result |
|---|---|
| `cargo test --workspace` | 92 passed, 0 failed (v0.6.3): 41 CLI unit + 2 daemon `--stop` integration + 9 MCP integration + 3 protocol unit + 12 core unit + 24 core integration + 1 daemon shutdown integration |
| `scripts\e2e-cli.ps1` | 230/230 passed on v0.6.2 (Git branches, trash/purge, project removal, 19 MCP clients, hidden folders + watcher refresh) |
| `npm run build` in `apps/desktop` | passed (`tsc --noEmit` clean + `vite build`, v0.6.3) |
| `cargo check` Tauri shell (`apps/desktop/src-tauri`, GNU toolchain) | passed (v0.6.3, `Cargo.lock` updated as well) |
| Local npm packaging smoke test (`npm/build.mjs` with a fake `linux-x64` asset, `snapback.js`, `node --check`) | passed on v0.6.2: main package 0.6.2 + `optionalDependencies`, `tar.gz` extraction + `chmod`, wrapper forwards args/exit code and reports a missing platform package; npm publishing not run yet (waiting for the account owner step) |
| PTY test of the CLI menu (ID/EN, 100x34 and 60x20) | passed on v0.6.0: the muted **Support the developer** / **Dukung developer** row sits above **Quit/Keluar**, |
| Release workflow YAML | valid (`build` + `release` jobs); `.github/workflows/npm.yml` valid (`tag` input, `id-token: write`, 5 steps) |
| Desktop UI test harness (Tauri mock + Chrome CDP) | 463 checks passed, 0 failed for v0.5.0 (Branch & Remove project dialogs; EN/ID, light/dark); not re-run for v0.6.3 |
| Screenshot visual checks | 24 v0.5.0 screenshots reviewed (Branches tab, Activity, delete confirmation, new branch form, non-repo/subfolder/empty/detached HEAD states, Remove project dialog) |
| Local installer bundle (`npx tauri build --debug --bundles nsis --no-sign`, GNU toolchain) | last verified on v0.3.0 (`Snapback_0.3.0_x64-setup.exe`, 58.59 MiB; setup icon matches `snapback-desktop.exe`); v0.6.3 has not been re-bundled on this machine (the installer is built by the release workflow) |

## Known limitations

- End-to-end verification in this repo runs on Windows. Unix paths (Unix domain socket, executable mode) are implemented and covered by unit tests, but have not been run end-to-end on a Unix machine.
- Plain-language summaries are deterministic path-pattern heuristics — not semantic code understanding.
- `UndoRun` relies on the `snap_before`/`snap_after` recorded by Snapback; changes made outside the run window cannot be attributed to a subagent.
- The `mcp-config` helper writes to each client's standard config location; for clients outside the list, copy the examples in `docs/mcp-configs.en.md`.
- The Tauri desktop app requires WebView2 (Windows) / WebKitGTK (Linux) tooling to build; see *Desktop app*. Verified on this machine for v0.6.3: `cargo test --workspace` 92/92 passed, `npm run build` passed, and `cargo check` for the Tauri shell (`apps/desktop/src-tauri`) passed. Earlier v0.6.2 verification: `scripts\e2e-cli.ps1` 230/230 passed and a local npm packaging smoke test (`npm/build.mjs` + wrapper) passed. The PTY test of the CLI support menu passed on v0.6.0 (ID/EN, compact sizes, browser failure, `Esc` back). The dialog-specific v0.5.0 UI harness (Tauri mock + Chrome CDP) passed 463 checks with 24 screenshots reviewed (not re-run for v0.6.3). The local NSIS installer bundle (`Snapback_0.3.0_x64-setup.exe`) has not been rebuilt for v0.6.3; the release installer is built by the release workflow. npm installation on Linux/macOS and publishing to npm have not been run on this machine (published through the `npm.yml` workflow after the account owner sets up Trusted Publishing). Release installers are signed only when signing secrets are configured; without them, Windows SmartScreen may show an *Unknown publisher* warning (installer status `NotSigned`), macOS Gatekeeper may block the app, while Linux needs no OS signing (see [`docs/release-signing.en.md`](docs/release-signing.en.md)). The Tauri library uses `crate-type = ["staticlib", "rlib"]` (no `cdylib`) so it can link with GNU ld on Windows.
- `session-snapback.json` at the root is only an OpenCode session export archive and is not read by Snapback.

## License

MIT.
