# Snapback

Mesin waktu lokal (*local-first time machine*) untuk vibe coding & multi-agent AI. Snapback memantau folder proyek, menyimpan snapshot terkompresi di luar folder proyek, lalu membiarkan kamu mengembalikan proyek ke titik aman mana pun — penuh, hanya file tertentu, atau membatalkan perubahan satu subagent saja.

Semua berjalan 100% lokal dan offline: tanpa cloud, tanpa API key, tanpa LLM. Ringkasan perubahan ditulis dalam bahasa manusia oleh generator deterministik (`snapback-core::summary`).

**Unduh build siap pakai** untuk Windows, Linux, dan macOS di tab [Releases](https://github.com/yuwanch3/Snapback/releases).

## Fitur

- **Passive watcher** — `snapbackd` mengelompokkan rentetan edit menjadi satu snapshot utuh (quiet period 2,5 dtk, batas tunggu 10 dtk).
- **Snapshot terdeduplikasi** — blob disimpan per project dengan blake3 + zstd, ditulis atomik, di luar folder proyek.
- **Ringkasan bahasa awam** — mis. *"Mengubah 2 file tampilan UI, menambah 1 file baru, dan memperbarui daftar library."*
- **Restore aman** — selalu membuat *safety snapshot* lebih dulu, memindahkan file yang dihapus ke trash internal, dan tidak pernah menghapus file yang tidak pernah terlacak (`.env`, file `.gitignore`, dsb).
- **Tiga cakupan restore** — `FullProject`, `OnlyFiles { rel_paths }`, `UndoRun { run_id }`.
- **Undo per subagent** — deteksi konflik bila file sudah diubah lagi setelah run selesai (exit 2), bisa dipaksa dengan `--force`; undo sebagian file lewat `--run <id> --files ...`.
- **Peringatan agent aktif** — restore ditolak (exit 3) bila ada aktivitas tulis dalam 3 detik terakhir, kecuali `--ignore-active`.
- **Wrapper & hook** — `snapback run -- <agent>` mewariskan `SNAPBACK_SESSION_ID`; `snapback hook --event subagent-start|subagent-end` mencatat hierarki run/subagent.
- **MCP server** — `snapback mcp` lewat stdio JSON-RPC 2.0, semua log ke `stderr`.
- **Asisten config MCP** — `snapback mcp-config` mendeteksi config Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex CLI; merge tanpa menghapus isi yang ada dan selalu membuat backup.
- **GC & retensi** — hapus snapshot tak berlabel yang lebih tua dari 30 hari atau saat anggaran 2 GB/proyek terlampaui; snapshot berlabel, snapshot yang **disimpan permanen** (bintang), dan snapshot terbaru selalu dipertahankan; blob yatim dan trash lama dibersihkan.
- **Aplikasi desktop Tauri v2** — toolbar dengan pemilih proyek, status pemantauan, tombol **"Buat titik aman"**, **"Hubungkan AI"**, dan **"Pengaturan"**; sidebar rel waktu dengan tab **Semua / Disimpan**; panel detail dengan tab **File berubah** dan **Sesi agent** (restore penuh, per file, atau batalkan sesi/subagent); diff berwarna; dialog konflik, peringatan agent aktif, hasil pemulihan + salin pesan AI, ubah nama, dan helper MCP; tema terang/gelap/ikut sistem serta bahasa Indonesia/English.

## Struktur repositori

```
snapback/
├── Cargo.toml                     # workspace Rust
├── SPEC.md                        # spesifikasi produk
├── crates/
│   ├── snapback-protocol/         # tipe request/response IPC + event
│   ├── snapback-core/             # storage, db, summary, watcher, restore, gc, config
│   ├── snapback-daemon/           # snapbackd: IPC server, state per project, auto-spawn client
│   └── snapback-cli/              # snapback: CLI, `mcp`, `mcp-config`
├── apps/desktop/                  # Tauri v2 + React + TypeScript + Tailwind
│   └── src-tauri/                 # shell Rust Tauri (tray, bridge IPC, MCP helper)
├── docs/mcp-configs.md            # contoh config MCP per client + referensi tool
├── scripts/
│   ├── e2e-cli.ps1                # uji end-to-end CLI + daemon (Windows PowerShell)
│   └── gen-icons.ps1              # generator ikon aplikasi desktop
└── session-snapback.json          # arsip export session OpenCode (tidak dipakai runtime)
```

## Prasyarat

- Rust stable (edition 2021). Di mesin pengembangan: `rustc 1.100.1`, target `x86_64-pc-windows-gnu`.
- Node.js 20+ dan npm (hanya untuk aplikasi desktop).
- Windows: toolchain MSVC **atau** GNU. Di repo ini build diverifikasi dengan WinLibs MinGW-w64 (gcc 16.2.0) + target `x86_64-pc-windows-gnu`:

  ```powershell
  $env:PATH = "C:\tools\winlibs\mingw64\bin;$env:PATH"
  cargo +stable-x86_64-pc-windows-gnu build --workspace
  ```

- Linux/macOS: `cargo build --workspace` (butuh `pkg-config`, `libsqlite3` tidak perlu karena `rusqlite` memakai fitur `bundled`). Untuk aplikasi desktop Linux tambahkan `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `patchelf`.

## Build

```bash
cargo build --workspace              # debug: target/debug/snapback(.exe) + snapbackd(.exe)
cargo build --workspace --release    # release: target/release/...
```

`snapback` dapat bekerja sendiri: bila `snapbackd` belum berjalan, CLI/daemon client menyalakannya otomatis di background (mencari `snapbackd` di sebelah binary `snapback`, lalu mode satu-binary `snapback daemon`). Binary `snapbackd` terpisah juga tersedia.

## Mulai cepat (CLI)

```bash
cd ~/proyek-kamu
snapback watch                                   # mulai memantau folder ini
snapback list                                    # daftar snapshot (terbaru dulu)
snapback diff 2                                  # diff baris untuk snapshot #2
snapback pin 3                                   # simpan permanen (tidak akan dihapus GC)
snapback unpin 3                                 # lepas simpanan permanen
snapback label 3 "Arsip sebelum redesign"        # beri / ubah label snapshot lama
snapback label 3 --clear                         # hapus label

# edit file / jalankan agent ...
snapback checkpoint --reason "Sebelum refactor"  # checkpoint manual (label bebas)

snapback restore 1                               # pulihkan seluruh proyek ke snapshot #1
snapback restore 1 --files src/app.txt           # hanya file tertentu
snapback restore 1 --ignore-active               # lewati peringatan agent masih menulis

# bungkus agent apa pun; stdin/stdout/stderr diteruskan apa adanya
snapback run -- opencode
snapback run -- codex
SNAPBACK_SESSION_ID=<id> snapback run -- claude   # atau pakai ID sesi yang sudah ada

snapback runs                                    # daftar run / subagent
snapback restore --run <run_id>                  # batalkan perubahan satu run
snapback restore --run <run_id> --force          # timpa walau ada konflik
snapback restore --run <run_id> --files src/a.ts # batalkan sebagian file milik run itu

snapback gc                                      # bersihkan snapshot lama + blob yatim
snapback status                                  # status daemon + project terdaftar
```

Semua perintah menerima `--json` (global) untuk output mesin. `snapback watch`, `checkpoint`, `pin`, `unpin`, `label`, `list`, `diff`, `restore`, `run`, `hook`, `runs`, `gc`, `status`, `mcp-config` menerima `--path`/`--root` bila dijalankan di luar folder proyek.

### Kode keluar `restore`

| Kode | Arti |
|---|---|
| `0` | Berhasil (atau tidak ada yang perlu diubah) |
| `1` | Kesalahan umum / validasi |
| `2` | Konflik: file sudah berubah lagi setelah run/subagent selesai. Ulangi dengan `--force` atau pilih file tertentu |
| `3` | Peringatan agent masih aktif menulis (≤ 3 dtk terakhir). Ulangi dengan `--ignore-active` |

Saat `restore` sukses, output memuat baris `[Snapback] ...` berisi ringkasan siap tempel ke chat AI agar konteks agent kembali sinkron dengan isi disk.

### Hook subagent

```bash
RUN_ID=$(snapback hook --event subagent-start --actor opencode/helper --task "Rapikan API")
# ... subagent bekerja ...
snapback hook --event subagent-end --run-id "$RUN_ID"
```

`hook subagent-start` mencetak `RUN_ID` ke stdout (pakai `--parent-run` untuk mencatat hierarki); `hook subagent-end` tanpa `--run-id` memakai `SNAPBACK_RUN_ID` lalu `SNAPBACK_SESSION_ID` dari environment. `snapback run` menyetel kedua variabel itu ke ID run untuk proses agent dan seluruh child process-nya.

## MCP server

```bash
snapback mcp                 # server stdio JSON-RPC 2.0 (1 pesan JSON per baris)
snapback mcp-config          # pratinjau config client yang terdeteksi
snapback mcp-config --client claude-code --install
snapback mcp-config --install   # semua config yang terdeteksi
```

Tool yang diekspos: `snapback_checkpoint`, `snapback_begin_run`, `snapback_end_run`, `snapback_list`, `snapback_restore`. Bentuk `scope`: `{"type":"full_project"}`, `{"type":"only_files","rel_paths":[...]}`, `{"type":"undo_run","run_id":"..."}`.

Aturan `stdout`: hanya frame JSON-RPC. Semua log (`tracing`) dan error ditulis ke `stderr`. Contoh config per client (Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex CLI) ada di [`docs/mcp-configs.md`](docs/mcp-configs.md). Helper `mcp-config` membuat backup `*.snapback-backup-YYYYMMDD-HHMMSS` sebelum menulis dan idempoten saat dijalankan ulang. Status pratinjau: `akan_ditambahkan` (entri belum ada), `akan_diperbarui` (entri Snapback ada tapi berbeda, mis. path binary lama), `sudah_terpasang`.

## Cara kerja singkat

```
snapback (CLI / MCP / Desktop)  ──IPC lokal──▶  snapbackd  ──▶  SQLite + blob store
                                                    │
                                                    └── notify watcher per project
```

- **IPC**: Named Pipe `snapbackd-<user>` di Windows; Unix domain socket `<data_dir>/run/<endpoint>.sock` di Unix. Pesan berupa satu baris JSON (`DaemonRequest` → `DaemonResponse`). Event streaming memakai request `SubscribeEvents { root_path }` (event: `snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `watcher_error`, `projects_changed`).
- **Single instance**: `snapbackd` mengambil lock `<data_dir>/run/daemon.lock` dan menulis `daemon.pid`; socket Unix basi dibersihkan otomatis saat start.
- **Watcher**: hard-ignore `.git`, `node_modules`, `target`, `.next`, `dist`, `build`, `__pycache__`, `.venv`, `.snapback`; menghormati `.gitignore`; melewati file > 15 MB; symlink tidak diikuti.
- **Snapshot**: manifest `snapshot_files` mencatat `rel_path`, `blob_hash`, `size_bytes`, `is_executable`; tabel `snapshots` punya kolom `label` (catatan manual) dan `pinned` (disimpan permanen). Perubahan dihitung relatif terhadap snapshot sebelumnya saat `list`/`diff`.
- **Restore**: `paused` flag per project mencegah feedback loop; file yang ditambahkan setelah target dipindah ke `<data_dir>/trash/<project_id>/<timestamp>/<rel_path>` (tidak dihapus); file yang dikunci editor di-retry 3× dengan jeda 100 ms; mode executable dipulihkan di Unix.
- **UndoRun**: file yang disentuh = selisih `snap_before` dan `snap_after` milik run; hash disk saat ini dibandingkan dengan `snap_after` untuk mendeteksi konflik; `filter_rel_paths` membatasi undo ke sebagian file.
- **GC**: default retensi 30 hari dan anggaran 2 GB/proyek; snapshot berlabel (non-safety), snapshot yang disimpan permanen (`pinned`), dan snapshot terbaru selalu dipertahankan; blob yatim dan folder trash yang lebih tua dari masa retensi dihapus. Daemon menjalankan auto-GC berkala (`auto_gc: true`, tiap 3600 dtk).

## Rilis otomatis (GitHub Actions)

- **CI** (`.github/workflows/ci.yml`): di setiap push ke `main`/PR — `cargo test --workspace` + `npm run build` di Ubuntu, dan E2E `scripts/e2e-cli.ps1` di Windows.
- **Release** (`.github/workflows/release.yml`): dipicu tag `v*` (atau manual lewat *Run workflow*). Matriks build:

  | Platform | Runner | Target | Bundel desktop | CLI |
  |---|---|---|---|---|
  | Windows x64 | `windows-latest` | `x86_64-pc-windows-msvc` | installer NSIS | `snapback-cli-windows-x64.zip` |
  | Linux x64 | `ubuntu-22.04` | `x86_64-unknown-linux-gnu` | `.deb`, `.AppImage` | `snapback-cli-linux-x64.tar.gz` |
  | macOS arm64 | `macos-15` | `aarch64-apple-darwin` | `.dmg` | `snapback-cli-macos-arm64.tar.gz` |
  | macOS x64 | `macos-15-intel` | `x86_64-apple-darwin` | `.dmg` | `snapback-cli-macos-x64.tar.gz` |

  Semua aset diunggah ke tab **Releases** pada tag tersebut. Build macOS tidak di-sign/notarize (Gatekeeper akan menandai aplikasi dari internet; buka lewat *Open Anyway* atau build sendiri). Installer Windows (NSIS) memakai ikon aplikasi Snapback untuk file setup maupun uninstaller-nya (`bundle.windows.nsis.installerIcon` dan `uninstallerIcon` di `apps/desktop/src-tauri/tauri.conf.json`).

Untuk membuat rilis: `git tag v0.3.0 && git push origin v0.3.0`.

## Lokasi data & konfigurasi

Data dir default (di luar folder proyek):

| OS | Lokasi |
|---|---|
| Windows | `%APPDATA%\snapback\Snapback\data` (mengikuti `directories::ProjectDirs`) |
| macOS | `~/Library/Application Support/dev.snapback.Snapback` |
| Linux | `~/.local/share/snapback` (mengikuti `XDG_DATA_HOME`) |

Isi data dir:

```
<data_dir>/
├── snapback.db                 # SQLite (projects, snapshots, snapshot_files, agent_runs)
├── config.json                 # opsional: EngineConfig (dibuat manual)
├── projects/<project_id>/blobs/<2 hex>/<blake3>   # blob zstd
├── trash/<project_id>/<timestamp>/<rel_path>      # file yang dihapus saat restore
└── run/daemon.lock, daemon.pid, <endpoint>.sock
```

`config.json` (semua kunci opsional, nilai default di bawah):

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

Variabel lingkungan yang dikenali:

| Variabel | Fungsi |
|---|---|
| `SNAPBACK_DATA_DIR` | Override data dir (dipakai juga oleh daemon yang di-auto-spawn) |
| `SNAPBACK_IPC_NAME` | Override nama endpoint IPC (named pipe / nama file socket) |
| `SNAPBACK_DAEMON_BIN` | Path binary daemon yang dipakai saat auto-spawn |
| `SNAPBACK_SESSION_ID` | ID sesi agent untuk `snapback run` (bila sudah punya sesi) |
| `SNAPBACK_RUN_ID` | ID run aktif untuk `snapback hook --event subagent-end` |
| `SNAPBACK_BIN` | Path binary `snapback` untuk desktop app |
| `SNAPBACK_MAX_FILE_MB` | Override `max_file_size_bytes` (MB) |
| `SNAPBACK_RETENTION_DAYS` | Override `retention_days` |
| `SNAPBACK_MAX_PROJECT_MB` | Override `max_project_bytes` (MB) |
| `SNAPBACK_MCP_CONFIG_ROOT` | Root folder alternatif untuk deteksi config MCP (dipakai test) |
| `SNAPBACK_MCP_COMMAND` | Command yang ditulis ke config MCP (default: path binary saat ini) |
| `RUST_LOG` | Filter log `tracing` (mis. `debug`); selalu ke `stderr` |

## Aplikasi desktop (`apps/desktop`)

Tauri v2 + React 18 + TypeScript + Tailwind. Jendela 1280×800 (minimum 900×640), satu halaman tanpa scroll kecuali daftar snapshot, daftar file, diff, dan isi dialog.

- **Toolbar**: pemilih proyek (radio proyek, **Tambah folder**, **Berhenti memantau**), pill status pemantauan (`Memantau` / `Pemantauan berhenti` / `Agent aktif`), tombol **"Buat titik aman"**, **"Hubungkan AI"**, dan **"Pengaturan"**.
- **Sidebar rel waktu**: tab **Semua / Disimpan**, snapshot dikelompokkan per hari dari yang terbaru; titik terpilih terisi, baris di atasnya diberi tanda `↺ akan dibatalkan`, snapshot berbintang dan berlabel tampil dengan judulnya; navigasi panah Atas/Bawah.
- **Panel detail**: header (judul, waktu, sumber, tombol **Simpan** bintang, **Beri nama**, dan **Kembali ke titik ini** / **Pulihkan n file**), tab **File berubah** (diff per baris, file biner, perubahan mode, diff terpotong) dan **Sesi agent** (penuh, per file, atau per subagent; konflik dan peringatan agent aktif ditangani lewat dialog).
- **Dialog**: hasil pemulihan dengan jumlah file + **Salin pesan untuk AI**, konflik (`Tetap timpa`), peringatan agent aktif, ubah nama, pengaturan (tema, bahasa, autostart, buka folder data, bersihkan riwayat), dan **Hubungkan AI** (status config MCP, lihat entri, pasang/perbarui).
- **Tema & bahasa**: Terang / Gelap / Ikut sistem (default mengikuti OS, tersimpan di `localStorage`) dan Indonesia / English (default mengikuti bahasa sistem). Semua teks UI diterjemahkan; nama file, path, label, dan isi diff tidak diubah.
- **Installer Windows**: ikon file `Snapback_<versi>_x64-setup.exe` di File Explorer memakai ikon aplikasi (`bundle.windows.nsis.installerIcon` dan `uninstallerIcon` di `src-tauri/tauri.conf.json`), bukan ikon default NSIS.

```powershell
cd apps\desktop
npm install
npm run build            # tsc --noEmit && vite build  -> dist/
npm run tauri dev        # jalankan app (butuh Rust + toolchain Tauri)
npm run tauri build      # bundel installer

# sidecar: salin binary snapback ke nama target triple sebelum `tauri build`
Copy-Item ..\..\target\release\snapback.exe src-tauri\binaries\snapback-<target-triple>.exe
```

Contoh nama file sidecar di mesin pengembangan: `snapback-x86_64-pc-windows-gnu.exe` dan `snapback-x86_64-pc-windows-msvc.exe` (keduanya sudah ada di `apps/desktop/src-tauri/binaries/`). Rust shell Tauri berada di workspace terpisah (`[workspace]` di `apps/desktop/src-tauri/Cargo.toml`) dengan `snapback` sebagai `externalBin`; `build.rs` mengekspor `SNAPBACK_TARGET_TRIPLE` dari `TARGET`.

Command Tauri yang dipakai frontend (`apps/desktop/src/api.ts` → `src-tauri/src/lib.rs`): `bootstrap`, `list_projects`, `ensure_project`, `watch_project`, `unwatch_project`, `list_snapshots`, `list_runs`, `snapshot_diff`, `set_snapshot_pinned`, `set_snapshot_label`, `create_checkpoint`, `restore`, `gc`, `mcp_plan`, `mcp_install`, `set_autostart`, `hide_to_tray`, `open_data_dir`. Event daemon (`snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `watcher_error`, `projects_changed`) diteruskan ke frontend lewat event Tauri `snapback://event`.

## Pengujian

```bash
cargo test --workspace       # 36 test (7 unit CLI + 4 integrasi MCP + 2 unit protocol + 7 unit core + 16 integrasi core)
cd apps/desktop && npm run build
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\e2e-cli.ps1   # E2E CLI + daemon (Windows)
```

Cakupan E2E (`scripts\e2e-cli.ps1`, 99 pemeriksaan): watch + checkpoint, deteksi perubahan, watcher otomatis, list + diff, `pin` / `unpin` / `label` (termasuk `--clear`), restore penuh (safety snapshot, trash, file sensitif utuh), peringatan edit aktif (exit 3), restore selektif `--files`, `run` + undo run + konflik (exit 2) + `--force`, hook subagent + undo sebagian file, GC, status, dan helper `mcp-config` (deteksi, pratinjau tanpa menulis, backup, merge yang mempertahankan config user, idempoten, TOML Codex, penolakan client tak dikenal). Uji MCP ada di `crates/snapback-cli/tests/mcp_tests.rs`.

Hasil verifikasi terakhir di mesin pengembangan (Windows, target `x86_64-pc-windows-gnu`):

| Pemeriksaan | Hasil |
|---|---|
| `cargo test --workspace` | 36 lulus, 0 gagal |
| `scripts\e2e-cli.ps1` | 99/99 lulus (restore penuh, `--files`, undo sesi/subagent, konflik + `--force`, peringatan agent aktif, GC, MCP) |
| `npm run build` di `apps/desktop` | lulus (`tsc --noEmit` bersih + `vite build`) |
| Harness uji UI desktop (mock Tauri + Chrome CDP) | 862 check lulus: 4 kombinasi tema×bahasa, 900×640 / 1280×800 / 1050 / 1920×1080, dialog, restore, MCP, drag-and-drop, event daemon |
| Pemeriksaan visual screenshot | 40 screenshot ditinjau (tema terang/gelap, ID/EN, semua state kosong, dialog, diff) |
| Bundel installer lokal (`npx tauri build --debug --bundles nsis --no-sign`, toolchain GNU) | lulus, menghasilkan `Snapback_0.3.0_x64-setup.exe` (58,59 MiB); ikon file setup identik dengan ikon `snapback-desktop.exe` (dicek via `Icon.ExtractAssociatedIcon`) |

## Batasan yang diketahui

- Verifikasi end-to-end di repo ini dijalankan di Windows. Jalur Unix (Unix domain socket, mode executable) sudah diimplementasikan dan diuji di unit test, tetapi belum dijalankan end-to-end di mesin Unix.
- Ringkasan bahasa manusia bersifat heuristik deterministik berbasis pola path — bukan pemahaman semantik kode.
- `UndoRun` mengandalkan `snap_before`/`snap_after` yang direkam Snapback; perubahan yang terjadi di luar jendela run tidak bisa diatribusikan ke subagent.
- Helper `mcp-config` menulis ke lokasi config standar per client; untuk client di luar daftar, salin contoh di `docs/mcp-configs.md`.
- Aplikasi desktop Tauri memerlukan toolchain WebView2 (Windows) / WebKitGTK (Linux) untuk dibangun; lihat bagian *Aplikasi desktop*. Sudah diverifikasi di mesin ini: `cargo test --workspace` 36/36 lulus, `npm run build` lulus, harness UI 862 check lulus, 40 screenshot ditinjau, dan bundel installer NSIS lokal (`npx tauri build --debug --bundles nsis --no-sign` dengan toolchain GNU) menghasilkan `Snapback_0.3.0_x64-setup.exe` yang ikon file-nya sama dengan ikon aplikasi (linker GNU mengeluarkan peringatan *multiple non-default manifests* yang tidak menggagalkan build). Installer rilis tidak di-sign, jadi Windows SmartScreen dapat menampilkan peringatan saat pertama dibuka. Library Tauri memakai `crate-type = ["staticlib", "rlib"]` (tanpa `cdylib`) agar bisa ditautkan dengan GNU ld di Windows.
- `session-snapback.json` di root hanyalah arsip export session OpenCode dan tidak dibaca oleh Snapback.

## Lisensi

MIT.
