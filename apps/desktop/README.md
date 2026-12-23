# Snapback Desktop

UI desktop Snapback: Tauri v2 + React 18 + TypeScript + Tailwind CSS.

## Prasyarat

- Rust stable + toolchain Tauri v2 (Windows: WebView2 + Build Tools; Linux: `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `patchelf`).
- Node.js 20+ dan npm.
- Binary `snapback` (CLI + MCP + host daemon) dari root workspace: `cargo build --release --workspace`.

## Menjalankan saat pengembangan

```powershell
cd apps\desktop
npm install
npm run build          # cek TypeScript (tsc --noEmit) + build Vite ke dist/
npm run tauri dev      # jendela + tray; frontend dari http://localhost:1420
```

Shell Tauri ada di `src-tauri/` dan merupakan workspace Cargo terpisah (`[workspace]` di `Cargo.toml`) agar dependensi GUI tidak masuk ke workspace inti. `crate-type` library-nya `["staticlib", "rlib"]` — `cdylib` sengaja tidak dipakai karena tidak dibutuhkan untuk desktop dan membuat GNU ld di Windows gagal dengan `export ordinal too large`.

## Sidecar `snapback`

`tauri.conf.json` memakai `bundle.externalBin: ["binaries/snapback"]`. Tauri mencari file dengan nama `snapback-<target-triple>` (`.exe` di Windows) di `src-tauri/binaries/`. Sebelum `tauri build`, salin binary release dengan nama yang sesuai:

```powershell
# Windows GNU (target yang dipakai di mesin pengembangan)
Copy-Item ..\..\target\release\snapback.exe src-tauri\binaries\snapback-x86_64-pc-windows-gnu.exe
# Windows MSVC
Copy-Item ..\..\target\release\snapback.exe src-tauri\binaries\snapback-x86_64-pc-windows-msvc.exe
```

```bash
# Linux x64
cp ../../target/release/snapback src-tauri/binaries/snapback-x86_64-unknown-linux-gnu
# macOS Apple Silicon
cp ../../target/release/snapback src-tauri/binaries/snapback-aarch64-apple-darwin
```

Saat runtime, bridge mencari binary `snapback` dengan urutan: `SNAPBACK_BIN` → folder executable desktop (`snapback[.exe]`, lalu `snapback-<TARGET_TRIPLE>[.exe]`) → `src-tauri/binaries/snapback-<TARGET_TRIPLE>[.exe]` (dev) → `src-tauri/binaries/snapback[.exe]` (dev). Triple diambil dari `cargo:rustc-env=SNAPBACK_TARGET_TRIPLE` di `build.rs`. Daemon (`snapbackd` atau `snapback daemon`) di-auto-spawn oleh binary tersebut.

## Fitur UI

- Popover tray + mode jendela; pemilih project dan indikator status (`Watching` / `Agent active`).
- Timeline slider horizontal (penanda snapshot yang disimpan permanen) + filter **Semua / Disimpan** + daftar kartu ringkasan (`jam — relatif`, ringkasan bahasa awam, badge `+ Baru` / `~ Diubah` / `- Dihapus`, tombol bintang **"Simpan permanen"**, badge **"Disimpan"**, label, tombol **"Balikin ke Titik Ini"**).
- Editor label pada panel detail untuk memberi, mengubah, atau menghapus label snapshot lama.
- Tampilan diperluas per sesi: daftar subagent/run dengan **"Batalkan bagian ini saja"** dan checkbox file individual.
- Modal konflik (exit 2) dengan pilihan timpa paksa atau batalkan file terpilih; modal peringatan agent aktif (exit 3).
- Tombol **"Copy pesan untuk AI"** setelah restore.
- Helper koneksi MCP 1-klik: rencana (`mcp_plan`) lalu pasang (`mcp_install`) dengan backup otomatis.
- Toggle *"Jalankan saat komputer menyala"* (`tauri-plugin-autostart`), buka data dir, sembunyikan ke tray.
- Event real-time dari daemon lewat channel Tauri `snapback://event` (`snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `watcher_error`, `projects_changed`).

## Build bundel

```powershell
npm run build
npm run tauri build
```

Ikon di `src-tauri/icons/` dihasilkan oleh `scripts/gen-icons.ps1`.
