<p align="right"><a href="mcp-configs.en.md">English</a> · <strong>Bahasa Indonesia</strong></p>

# Konfigurasi MCP Snapback

Snapback menyediakan MCP server lokal lewat subcommand `snapback mcp` (transport **stdio**, JSON-RPC 2.0, satu pesan JSON per baris). Semua log perintah ini diarahkan ke `stderr`, sehingga `stdout` hanya berisi frame JSON-RPC.

Ada dua cara memasang:

1. **Otomatis (disarankan):**
   ```bash
   snapback mcp-config                                # lihat config yang terdeteksi (pratinjau)
   snapback mcp-config --client claude-desktop --install
   snapback mcp-config --install                      # pasang ke semua config yang terdeteksi
   ```
   Helper ini membuat backup `*.snapback-backup-YYYYMMDD-HHMMSS` sebelum menulis, melakukan merge tanpa menghapus konfigurasi lain (JSON/JSON5/TOML/YAML), dan aman dijalankan berulang (tidak menggandakan entri). Status entri: `akan ditambahkan`, `akan diperbarui` (entri Snapback ada tapi path binary berbeda), atau `sudah terpasang`.
   Untuk keperluan uji, `SNAPBACK_MCP_CONFIG_ROOT` mengganti root pencarian config dan `SNAPBACK_MCP_COMMAND` mengganti command yang ditulis.
2. **Manual:** salin contoh di bawah ini ke file konfigurasi AI client Anda. Ganti path absolut `snapback` sesuai lokasi binary di komputer Anda (mis. hasil `where snapback` di Windows atau `which snapback` di macOS/Linux).

> Setelah mengubah config, tutup lalu buka kembali aplikasi AI client (atau muat ulang jendela/agent) agar MCP server `snapback` terdaftar. Jangan menambahkan flag yang mencetak sesuatu ke `stdout` saat menjalankan `snapback mcp`.

## Daftar cepat

| Client | ID `--client` (alias) | Lokasi config | Format |
|---|---|---|---|
| Claude Desktop | `claude-desktop` (`claude`) | Windows: `%APPDATA%\Claude\claude_desktop_config.json` · macOS: `~/Library/Application Support/Claude/claude_desktop_config.json` · Linux: `~/.config/Claude/claude_desktop_config.json` | JSON `mcpServers` |
| Claude Code | `claude-code` (`claudecode`) | `~/.claude.json` | JSON `mcpServers` |
| OpenCode | `opencode` (`open-code`) | `~/.config/opencode/opencode.json` (Windows: `C:\Users\<nama>\.config\opencode\opencode.json`) | JSON `mcp` (`type: "local"`, `command: [..]`) |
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

Path di atas mengikuti home pengguna (`~` / `%USERPROFILE%`) dan folder config platform; di Windows `%APPDATA%` dipakai untuk Claude Desktop, Zed, dan Goose. `snapback mcp-config` (tanpa `--client`) hanya menampilkan client yang file config-nya sudah ada; `--client <id>` memilih satu client secara eksplisit (dan tetap boleh membuat file baru saat `--install`).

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

Jika sudah ada entri lain di `mcpServers`, tambahkan `"snapback"` sebagai kunci baru di dalam objek yang sama; jangan hapus entri lama.

## Claude Code

Cara termudah lewat CLI Claude Code (scope user):

```bash
claude mcp add --scope user snapback -- snapback mcp
```

Atau manual di `~/.claude.json`:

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

Untuk scope per-project, simpan bentuk yang sama di `.mcp.json` pada root proyek.

## OpenCode

`~/.config/opencode/opencode.json` (di Windows: `C:\Users\<nama>\.config\opencode\opencode.json`):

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

Jika `snapback` tidak ada di `PATH`, tulis path absolut sebagai elemen pertama array `command`, mis. `["C:\\Program Files\\Snapback\\snapback.exe", "mcp"]`.

## Cursor

`~/.cursor/mcp.json` (global) atau `.cursor/mcp.json` di dalam proyek:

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

`~/.codex/config.toml` — tambahkan blok berikut di akhir file (tidak perlu mengubah baris lain). Format yang sama dipakai Codex CLI, Codex Desktop, dan ChatGPT Desktop:

```toml
[mcp_servers.snapback]
command = "snapback"
args = ["mcp"]
```

Di Windows, escape backslash di dalam string TOML:

```toml
[mcp_servers.snapback]
command = "C:\\Program Files\\Snapback\\snapback.exe"
args = ["mcp"]
```

## Hermes Agent

`~/.hermes/config.yaml` — helper menambahkan blok berikut di bawah `mcp_servers:` (membuat section baru bila belum ada, tanpa mengubah key lain):

```yaml
mcp_servers:
  snapback:
    command: "snapback"
    args: ["mcp"]
```

Untuk path absolut di Windows, tulis `command: "C:\\Program Files\\Snapback\\snapback.exe"`.

## OpenClaw

`~/.openclaw/openclaw.json` (JSON5/JSONC, komentar dan trailing comma didukung):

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

Helper hanya menambahkan `mcp.servers.snapback` dan mempertahankan isi `mcp.servers` lain serta key lain seperti `gateway`.

## Google Antigravity (Desktop / CLI / IDE)

Antigravity App (Desktop), Antigravity IDE, dan Antigravity CLI (`agy`) berbagi satu konfigurasi MCP global di `~/.gemini/config/mcp_config.json`:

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

Di Windows: `C:\Users\<nama>\.gemini\config\mcp_config.json`. Helper memakai ID `antigravity` (alias `antigravity-desktop`, `antigravity-cli`, `antigravity-ide`, `agy`) dan menulis entri `mcpServers.snapback` tanpa menghapus server lain. Kamu juga bisa membuka file ini dari UI Antigravity lewat **MCP Servers** → **Copy Config File Path** / **View raw config**. Setelah mengubah file, restart Antigravity atau reconnect server dari panel MCP.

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

Windows: `%APPDATA%\Block\goose\config\config.yaml`; Unix: `~/.config/goose/config.yaml` — helper menambahkan blok berikut di bawah `extensions:` (membuat section baru bila belum ada):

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

## Agent lain yang memakai format standar `mcpServers`

Banyak klien MCP lain (mis. Roo Code, Jan, LibreChat, atau wrapper kustom) memakai bentuk JSON yang sama dengan Claude Desktop:

```json
{
  "mcpServers": {
    "snapback": {
      "command": "/path/absolut/ke/snapback",
      "args": ["mcp"]
    }
  }
}
```

## Tool yang tersedia

| Tool | Argumen wajib | Argumen opsional | Kegunaan |
|---|---|---|---|
| `snapback_checkpoint` | `project_path` | `reason` | Simpan snapshot dengan ringkasan bahasa manusia; `reason` disimpan sebagai label. Snapshot mencatat branch dan HEAD Git saat itu. |
| `snapback_begin_run` | `project_path`, `actor`, `task_summary` | `parent_run_id` | Mulai sesi/subagent untuk **satu tugas** (bukan sekali per koneksi); mengembalikan `run_id` untuk `end_run` atau undo selektif. |
| `snapback_end_run` | `run_id` | — | Akhiri sesi segera setelah tugas selesai; snapshot akhir dan file tersentuh dihitung. |
| `snapback_list` | `project_path` | `limit` (1–200, default 20) | Daftar snapshot terbaru beserta ringkasan dan label. Hanya membaca; tidak mendaftarkan atau memantau proyek. |
| `snapback_runs` | `project_path` | `limit` (1–100, default 20) | Daftar sesi/run (actor, waktu, tugas, aktif/selesai, file tersentuh; maksimal 30 file per sesi di output). Hanya membaca. |
| `snapback_diff` | `project_path`, `snapshot_id` | `max_files` (1–50, default 12), `max_lines` (1–400, default 80) | Daftar file + diff baris sebuah snapshot dibanding snapshot sebelumnya; output dipotong sesuai batas. Hanya membaca. |
| `snapback_status` | `project_path` | — | Status proyek: terdaftar atau belum, watcher, folder tersembunyi, jumlah snapshot, ringkasan terakhir, run aktif, dan branch/status Git. Hanya membaca; tidak mendaftarkan atau memantau proyek. |
| `snapback_restore` | `project_path` | `snapshot_id`, `scope`, `force_overwrite_conflicts`, `ignore_active_edits`, `switch_branch`, `ignore_branch_mismatch`, `files` (khusus `undo_run`) | Pulihkan proyek penuh, file terpilih, atau undo satu sesi/subagent. Destruktif: tampilkan daftar file dan minta konfirmasi user lebih dulu. |

Annotations MCP: `snapback_list`, `snapback_runs`, `snapback_diff`, dan `snapback_status` ditandai `readOnlyHint: true`, `idempotentHint: true` dan tidak memiliki efek samping (tidak mendaftarkan/memantau proyek). `snapback_restore` ditandai `destructiveHint: true`; `snapback_checkpoint`, `snapback_begin_run`, dan `snapback_end_run` bukan read-only. Semua tool memakai `openWorldHint: false`.

Disiplin run dan `undo_run`:

- Panggil `snapback_begin_run` sebelum mulai mengubah file untuk setiap tugas dan `snapback_end_run` segera setelah tugas selesai — bukan sekali per koneksi. Simpan `run_id`; bila hilang setelah chat baru atau konteks penuh, cari lewat `snapback_runs` (actor, waktu, tugas, file tersentuh).
- `undo_run` membatalkan **semua** perubahan file sejak snapshot awal run sampai akhir run, termasuk editan manual user yang terjadi di rentang waktu itu, bukan hanya perubahan AI.
- Sebelum memanggil `snapback_restore`, tampilkan daftar file yang akan dipulihkan/dihapus (dari `snapback_runs` atau `snapback_diff`) dan minta konfirmasi user.

Auto-run per koneksi (opsional, default mati):

- Set `SNAPBACK_MCP_AUTO_RUN=1` (nilai `true`, `yes`, `on` juga diterima) agar `snapback mcp` membuka satu run saat `initialize` (actor `mcp:<client>`, ringkasan `Sesi MCP otomatis (<client>)`) dan menutupnya saat koneksi berakhir/EOF. Seluruh perubahan selama koneksi, termasuk editan manual, masuk run itu.
- Setiap auto-run memegang lock file per run di `<data_dir>/run/auto-runs/`. Jika proses MCP dimatikan paksa sehingga run tidak tertutup, proses auto-run berikutnya untuk proyek yang sama hanya menutup run otomatis basi yang pemiliknya sudah mati (lock sudah dilepas OS) sebelum membuka run baru. Run auto-run milik proses MCP lain yang masih hidup dan run manual tidak disentuh.
- Karena auto-run membungkus seluruh koneksi, jangan gabungkan dengan `begin_run`/`end_run` per tugas pada client yang sama; pilih salah satu. Default mati supaya agent memakai run per tugas.

Bentuk `scope`:

```json
{ "type": "full_project" }
{ "type": "only_files", "rel_paths": ["src/App.tsx", "src/styles.css"] }
{ "type": "undo_run", "run_id": "<run_id dari snapback_begin_run>" }
```

`snapshot_id` wajib untuk `full_project` dan `only_files`, dan diabaikan untuk `undo_run`.

Penanganan konflik dan branch:

- Jika restore menghasilkan konflik, tool mengembalikan `isError: true` dengan `status: "conflict"` dan penjelasan langkah berikutnya (ulangi dengan `force_overwrite_conflicts: true` atau pilih `only_files`).
- Jika agent terdeteksi masih menulis, tool mengembalikan `isError: true` dengan `status: "active_edit_warning"`; ulangi setelah tulisan selesai atau dengan `ignore_active_edits: true`.
- Jika branch Git snapshot berbeda dari branch aktif, restore **tidak** dilakukan dan tool mengembalikan `isError: true` dengan `status: "branch_mismatch"`, `current_branch`, `snapshot_branch`, dan `can_switch`. Panggil ulang dengan `ignore_branch_mismatch: true` untuk memulihkan file saja tanpa pindah branch, atau `switch_branch: true` untuk pindah ke branch snapshot terlebih dahulu (bila `can_switch: true`) lalu memulihkan.

## Pemeriksaan cepat

Uji server MCP langsung dari terminal (di Windows bisa memakai PowerShell):

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"manual","version":"1.0"}}}' '{"jsonrpc":"2.0","method":"notifications/initialized"}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | snapback mcp
```

Output yang benar hanya berisi dua baris JSON-RPC: hasil `initialize` (id 1) dan daftar `tools` (id 2). Periksa juga rencana config tanpa menulis dengan `snapback mcp-config --client antigravity --json` atau `snapback mcp-config --client hermes --json`.
