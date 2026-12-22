# Konfigurasi MCP Snapback

Snapback menyediakan MCP server lokal lewat subcommand `snapback mcp` (transport **stdio**, JSON-RPC 2.0, satu pesan JSON per baris). Semua log perintah ini diarahkan ke `stderr`, sehingga `stdout` hanya berisi frame JSON-RPC.

Ada dua cara memasang:

1. **Otomatis (disarankan):**
   ```bash
   snapback mcp-config                                # lihat config yang terdeteksi (pratinjau)
   snapback mcp-config --client claude-desktop --install
   snapback mcp-config --install                      # pasang ke semua config yang terdeteksi
   ```
   Helper ini membuat backup `*.snapback-backup-YYYYMMDD-HHMMSS` sebelum menulis, melakukan JSON merge tanpa menghapus konfigurasi lain, dan aman dijalankan berulang (tidak menggandakan entri).
2. **Manual:** salin contoh di bawah ini ke file konfigurasi AI client Anda. Ganti path absolut `snapback` sesuai lokasi binary di komputer Anda (mis. hasil `where snapback` di Windows atau `which snapback` di macOS/Linux).

> Setelah mengubah config, tutup lalu buka kembali aplikasi AI client agar MCP server `snapback` terdaftar. Jangan menambahkan flag yang mencetak sesuatu ke `stdout` saat menjalankan `snapback mcp`.

## Daftar cepat

| Client | ID `--client` | Lokasi config | Format |
|---|---|---|---|
| Claude Desktop | `claude-desktop` | Windows: `%APPDATA%\Claude\claude_desktop_config.json` · macOS: `~/Library/Application Support/Claude/claude_desktop_config.json` · Linux: `~/.config/Claude/claude_desktop_config.json` | JSON `mcpServers` |
| Claude Code | `claude-code` | `~/.claude.json` | JSON `mcpServers` |
| OpenCode | `opencode` | `~/.config/opencode/opencode.json` | JSON `mcp` |
| Cursor | `cursor` | `~/.cursor/mcp.json` | JSON `mcpServers` |
| Windsurf | `windsurf` | `~/.codeium/windsurf/mcp_config.json` | JSON `mcpServers` |
| Codex CLI | `codex` | `~/.codex/config.toml` | TOML `[mcp_servers.snapback]` |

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

## Codex CLI

`~/.codex/config.toml` — tambahkan blok berikut di akhir file (tidak perlu mengubah baris lain):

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

## Agent lain yang memakai format standar `mcpServers`

Banyak klien MCP lain (mis. Cline, Roo Code, Jan, LibreChat, atau wrapper kustom) memakai bentuk JSON yang sama dengan Cursor:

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
| `snapback_checkpoint` | `project_path` | `reason` | Simpan snapshot dengan ringkasan bahasa manusia; `reason` disimpan sebagai label. |
| `snapback_begin_run` | `project_path`, `actor`, `task_summary` | `parent_run_id` | Mulai sesi/subagent; mengembalikan `run_id` untuk `end_run` atau undo selektif. |
| `snapback_end_run` | `run_id` | — | Akhiri sesi; snapshot akhir dan file tersentuh dihitung. |
| `snapback_list` | `project_path` | `limit` (1–200, default 20) | Daftar snapshot terbaru beserta ringkasan dan label. |
| `snapback_restore` | `project_path` | `snapshot_id`, `scope`, `force_overwrite_conflicts`, `ignore_active_edits` | Pulihkan proyek penuh, file terpilih, atau undo satu run. |

Bentuk `scope`:

```json
{ "type": "full_project" }
{ "type": "only_files", "rel_paths": ["src/App.tsx", "src/styles.css"] }
{ "type": "undo_run", "run_id": "<run_id dari snapback_begin_run>" }
```

`snapshot_id` wajib untuk `full_project` dan `only_files`, dan diabaikan untuk `undo_run`.

Jika restore menghasilkan konflik atau agent terdeteksi masih menulis, tool mengembalikan `isError: true` dengan penjelasan langkah berikutnya (mis. ulangi dengan `force_overwrite_conflicts: true` atau pilih `only_files`).

## Pemeriksaan cepat

Uji server MCP langsung dari terminal (di Windows bisa memakai PowerShell):

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"manual","version":"1.0"}}}' '{"jsonrpc":"2.0","method":"notifications/initialized"}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | snapback mcp
```

Output yang benar hanya berisi dua baris JSON-RPC: hasil `initialize` (id 1) dan daftar `tools` (id 2).
