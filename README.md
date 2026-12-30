<p align="right"><a href="README.en.md">English</a> · <strong>Bahasa Indonesia</strong></p>

<p align="center">
  <img src="docs/assets/snapback-banner.png" alt="Snapback — A time machine for your project folder" width="100%">
</p>

Mesin waktu lokal (*local-first time machine*) untuk vibe coding & multi-agent AI. Snapback memantau folder proyek, menyimpan snapshot terkompresi di luar folder proyek, lalu membiarkan kamu mengembalikan proyek ke titik aman mana pun — penuh, hanya file tertentu, atau membatalkan perubahan satu subagent saja.

Semua berjalan 100% lokal dan offline: tanpa cloud, tanpa API key, tanpa LLM. Ringkasan perubahan ditulis dalam bahasa manusia oleh generator deterministik (`snapback-core::summary`).

**Pasang CLI lewat npm** (Windows, Linux x64, macOS; butuh Node.js 18+):

```bash
npm install -g @yuwanch3/snapback
cd folder-proyek
snapback
```

Untuk update CLI, tutup aplikasi desktop Snapback dan aplikasi AI yang memakai Snapback, lalu jalankan:

```bash
snapback daemon --stop
npm install -g @yuwanch3/snapback@latest
```

Linux memerlukan glibc 2.34+ (x64).

**Unduh build siap pakai** untuk Windows, Linux, dan macOS di tab [Releases](https://github.com/yuwanch3/Snapback/releases) — zip/tar.gz CLI untuk yang tidak memakai Node, sekaligus installer aplikasi desktop.

<p align="center">
  <img src="docs/assets/Snapback-panel.png" alt="Aplikasi desktop Snapback: timeline snapshot, daftar file berubah, dan tampilan diff" width="100%">
</p>

## Fitur

<p align="center">
  <img src="docs/assets/MCP-feature.png" alt="Dialog Hubungkan AI dengan daftar config MCP klien" width="360">
</p>

- **Passive watcher** — `snapbackd` mengelompokkan rentetan edit menjadi satu snapshot utuh (quiet period 2,5 dtk, batas tunggu 10 dtk).
- **Pantau folder tersembunyi (opsional, default mati)** — per proyek bisa menyalakan pemantauan file/folder berawalan titik (`.github`, `.vscode`, `.env`, `.git`, dsb.) lewat `snapback watch --hidden`, tombol **"Folder tersembunyi"** di toolbar desktop, atau menu **Pengaturan**. Saat aktif, `.snapback` dan `.snapback-trash` tetap tidak pernah dilacak, dan `node_modules`, `target`, `dist`, `build`, `__pycache__` tetap diabaikan. Isi `.git` boleh terekam untuk observasi, tetapi restore selalu melewati path di dalam `.git` agar repositori tidak rusak.
- **Segarkan pemantauan** — `snapback watch --refresh` (tombol **Segarkan** di toolbar/menu proyek desktop) memasang ulang watcher, mengambil perubahan yang terlewat, membandingkan status branch Git, dan mencatat perubahan branch (switch/create/delete) yang terjadi saat tidak dipantau sebagai event timeline `source: git`.
- **Snapshot terdeduplikasi** — blob disimpan per project dengan blake3 + zstd, ditulis atomik, di luar folder proyek.
- **Ringkasan bahasa awam** — mis. *"Mengubah 2 file tampilan UI, menambah 1 file baru, dan memperbarui daftar library."*
- **Restore aman** — selalu membuat *safety snapshot* lebih dulu, memindahkan file yang dihapus ke trash internal, dan tidak pernah menghapus file yang tidak pernah terlacak (`.env`, file `.gitignore`, dsb).
- **Tiga cakupan restore** — `FullProject`, `OnlyFiles { rel_paths }`, `UndoRun { run_id }`.
- **Undo per subagent** — deteksi konflik bila file sudah diubah lagi setelah run selesai (exit 2), bisa dipaksa dengan `--force`; undo sebagian file lewat `--run <id> --files ...`.
- **Branch Git & event timeline** — setiap snapshot mencatat branch dan commit Git. Snapshot yang dibuat di branch lain memicu peringatan saat restore (exit 4) tanpa pernah pindah branch diam-diam; pilih tetap memulihkan file saja (`--ignore-branch`) atau pindah dulu (`--switch-branch`). Branch bisa dilihat, dibuat, dipindah, dan dihapus aman lewat CLI (`snapback branch ...`) maupun dialog Branch di desktop, memakai `git` CLI yang terpasang. Aksi branch saja (tanpa perubahan file), termasuk dari agent di luar Snapback, tercatat sebagai event timeline.
- **Sampah & hapus permanen** — `snapback delete <id>` memindahkan checkpoint ke sampah yang bisa dipulihkan (`snapback trash list|restore|purge`); hapus permanen selalu butuh `--yes`. Desktop punya tab **Sampah** dengan aksi pulihkan dan hapus permanen beserta konfirmasi.
- **Kelola proyek** — `snapback project remove` mengeluarkan proyek dari Snapback tanpa pernah menyentuh atau menghapus file proyek di disk. Default-nya masuk sampah proyek dan bisa dipulihkan (`snapback project restore`); mode `--permanent --yes` membersihkan seluruh riwayat dan blob proyek di Snapback saja.
- **Peringatan agent aktif** — restore ditolak (exit 3) bila ada aktivitas tulis dalam 3 detik terakhir, kecuali `--ignore-active`.
- **Wrapper & hook** — `snapback run -- <agent>` mewariskan `SNAPBACK_SESSION_ID`; `snapback hook --event subagent-start|subagent-end` mencatat hierarki run/subagent.
- **MCP server** - `snapback mcp` lewat stdio JSON-RPC 2.0, semua log ke `stderr`. Delapan tool: checkpoint, begin/end run, list, runs, diff, status, restore; tool baca bertanda read-only, restore bertanda destruktif, output diff/daftar file dibatasi.
- **Asisten config MCP** — `snapback mcp-config` mendukung 19 klien: Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex / ChatGPT Desktop, Hermes Agent, OpenClaw, Google Antigravity (Desktop / CLI / IDE), Gemini CLI, Qwen Code, VS Code / GitHub Copilot, Cline, Kilo Code, Zed, LM Studio, Kiro, Factory Droid, dan Goose. Helper mendeteksi lokasi config per platform, melakukan merge JSON/JSON5/TOML/YAML tanpa menghapus isi yang ada, dan selalu membuat backup.
- **MCP auto-activation** - begitu klien MCP terhubung, `snapback mcp` menyalakan daemon di latar dan mulai memantau folder proyek yang dipakai. Nonaktifkan dengan `SNAPBACK_MCP_AUTO_ACTIVATE=0` (atau `false|no|off`). Folder berisiko (root drive, home direktori, folder sistem) tidak di-auto-watch. Auto-run sesi per koneksi opsional lewat `SNAPBACK_MCP_AUTO_RUN=1` (default mati), dengan pembersihan auto-run basi bila proses MCP dimatikan paksa.
- **GC & retensi** — hapus snapshot tak berlabel yang lebih tua dari 30 hari atau saat anggaran 2 GB/proyek terlampaui; snapshot berlabel, snapshot yang **disimpan permanen** (bintang), dan snapshot terbaru selalu dipertahankan; blob yatim dan trash lama dibersihkan.
- **Aplikasi desktop Tauri v2** — toolbar dengan pemilih proyek (termasuk memulihkan proyek yang dihapus dari Snapback dan menu hapus proyek), tombol branch Git, status pemantauan, tombol **Segarkan** dan **Folder tersembunyi**, tombol **"Buat titik aman"**, **"Hubungkan AI"** (19 klien), dan **"Pengaturan"**; sidebar rel waktu dengan tab **Semua / Disimpan / Sampah**, grup hari yang bisa diciutkan, dan pemisah rentang waktu bernama buatan sendiri (disimpan per proyek di `localStorage`, nama kosong memakai label default sesuai bahasa); panel detail dengan tab **File berubah** dan **Sesi agent** (restore penuh, per file, atau batalkan sesi/subagent) serta aksi hapus ke sampah; diff berwarna; dialog konflik, peringatan agent aktif, peringatan beda branch (file saja atau pindah branch), konfirmasi hapus permanen, hasil pemulihan + salin pesan AI, ubah nama, dialog branch, dan helper MCP; tema terang/gelap/ikut sistem serta bahasa Indonesia/English.
- **Tray & autostart** — menutup jendela desktop menyembunyikannya ke tray (proses tetap berjalan dan watcher tetap aktif); aplikasi juga otomatis berjalan tersembunyi saat sign-in (default aktif, bisa dimatikan di **Pengaturan** tanpa ditimpa ulang saat peluncuran berikutnya).
- **Dukung developer** - tautan kecil di status bar desktop dan baris menu CLI utama; tidak ada popup, pengingat, atau ajakan otomatis.

## Struktur repositori

```
snapback/
├── Cargo.toml                     # workspace Rust
├── crates/
│   ├── snapback-protocol/         # tipe request/response IPC + event
│   ├── snapback-core/             # storage, db, summary, watcher, restore, gc, config
│   ├── snapback-daemon/           # snapbackd: IPC server, state per project, auto-spawn client
│   └── snapback-cli/              # snapback: CLI, `mcp`, `mcp-config`
├── apps/desktop/                  # Tauri v2 + React + TypeScript + Tailwind
│   └── src-tauri/                 # shell Rust Tauri (tray, bridge IPC, MCP helper)
├── docs/
│   ├── mcp-configs.md             # contoh config MCP per client + referensi tool
│   ├── mcp-configs.en.md          # versi bahasa Inggris
│   ├── release-signing.md         # panduan code signing & rilis
│   └── release-signing.en.md      # versi bahasa Inggris
├── scripts/
│   ├── e2e-cli.ps1                # uji end-to-end CLI + daemon (Windows PowerShell)
│   └── gen-icons.ps1              # generator ikon aplikasi desktop
└── session-snapback.json          # arsip export session OpenCode (tidak dipakai runtime)
```

## Prasyarat

- Rust stable (edition 2021). Di mesin pengembangan: `rustc 1.100.1`, target `x86_64-pc-windows-gnu`.
- Node.js 20+ dan npm (untuk aplikasi desktop; CLI lewat npm butuh Node.js 18+).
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

## Menu interaktif

Jalankan `snapback` tanpa subperintah dari terminal untuk membuka menu. Dari sana, kamu bisa memilih folder, mulai memantau, membuat dan memulihkan checkpoint, mengelola proyek, atau memasang konfigurasi MCP untuk aplikasi AI.

<p align="center">
  <img src="docs/assets/cli-menu.png" alt="Menu utama Snapback di terminal: pantau folder, hubungkan AI, jalankan perintah, dan pengaturan" width="480">
</p>

- **Navigasi:** `↑`/`↓` atau `k`/`j` untuk memilih, `Enter` untuk membuka, `Esc` untuk kembali, dan `q` untuk keluar saat tidak sedang mengetik. Gunakan `/` untuk mencari di daftar yang mendukung pencarian.
- **Folder baru:** membuka menu tidak mendaftarkan folder. Pilih **Pantau folder ini** untuk mulai memantau. Jika belum ada snapshot, Snapback membuat checkpoint **Titik awal**. Pemantauan tetap berjalan setelah menu ditutup.
- **Perintah CLI:** **Daftar perintah** menyalin pilihan ke prompt **Jalankan perintah** agar bisa ditinjau sebelum dijalankan. **Pengaturan** menyimpan pilihan bahasa dan tema.
- **Dukung developer:** baris **Dukung developer** (EN: **Support the developer**) ada di menu utama tepat di atas **Keluar**, setelah **Pengaturan**, dengan teks redup; saat dipilih sorotannya sama dengan item lain.

Subperintah tetap bisa dipakai langsung dalam skrip. Tanpa subperintah, jika stdin atau stdout bukan terminal, atau jika memakai `--json`, Snapback mencetak bantuan dan keluar dengan kode `2`.

## Mulai cepat (CLI)

```bash
cd ~/proyek-kamu
snapback watch                                   # mulai memantau folder ini
snapback watch --hidden                          # ikut pantau folder tersembunyi (mis. .github, .git)
snapback watch --no-hidden                       # matikan lagi pemantauan folder tersembunyi
snapback watch --refresh                         # pasang ulang watcher + ambil perubahan/branch yang terlewat
snapback unwatch                                 # berhenti memantau proyek ini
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
snapback restore 1 --switch-branch               # pindah ke branch snapshot lalu pulihkan
snapback restore 1 --ignore-branch               # pulihkan file saja walau beda branch

snapback delete 2                                # pindah checkpoint #2 ke sampah (bisa dipulihkan)
snapback trash list                              # lihat isi sampah checkpoint
snapback trash restore 2                         # pulihkan checkpoint #2 dari sampah
snapback trash purge 2 --yes                     # hapus permanen checkpoint #2
snapback delete 2 --permanent --yes              # hapus permanen langsung tanpa lewat sampah

snapback branch list                             # lihat branch lokal + branch aktif
snapback branch create fitur/login --switch      # buat branch baru dan langsung pindah
snapback branch switch main                      # pindah branch lewat git CLI
snapback branch delete fitur/login               # hapus aman (hanya branch yang sudah di-merge)
snapback branch events                           # riwayat aksi branch di timeline

snapback project list --include-trash            # proyek aktif + yang ada di sampah Snapback
snapback project remove                          # keluarkan proyek dari Snapback (bisa dipulihkan)
snapback project restore                         # pulihkan proyek yang dihapus dari Snapback
snapback project remove --permanent --yes        # hapus riwayat proyek di Snapback (folder proyek aman)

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
snapback daemon --stop                           # hentikan daemon (untuk update/uninstall)
```

Semua perintah menerima `--json` (global) untuk output mesin. `snapback watch`, `checkpoint`, `pin`, `unpin`, `label`, `list`, `diff`, `restore`, `run`, `hook`, `runs`, `gc`, `status`, `delete`, `trash`, `branch`, `project remove/restore`, dan `mcp-config` menerima `--path`/`--root` bila dijalankan di luar folder proyek.

### Kode keluar `restore`

| Kode | Arti |
|---|---|
| `0` | Berhasil (atau tidak ada yang perlu diubah) |
| `1` | Kesalahan umum / validasi |
| `2` | Konflik: file sudah berubah lagi setelah run/subagent selesai. Ulangi dengan `--force` atau pilih file tertentu |
| `3` | Peringatan agent masih aktif menulis (≤ 3 dtk terakhir). Ulangi dengan `--ignore-active` |
| `4` | Branch snapshot berbeda dari branch aktif. Restore belum dilakukan; ulangi dengan `--ignore-branch` (file saja) atau `--switch-branch` (pindah branch dulu) |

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

Tool yang diekspos: `snapback_checkpoint`, `snapback_begin_run`, `snapback_end_run`, `snapback_list`, `snapback_runs`, `snapback_diff`, `snapback_status`, `snapback_restore`. Bentuk `scope`: `{"type":"full_project"}`, `{"type":"only_files","rel_paths":[...]}`, `{"type":"undo_run","run_id":"..."}`. `snapback_restore` menerima opsional `switch_branch`, `ignore_branch_mismatch`, dan `files` (untuk `undo_run`); saat branch snapshot berbeda, tool mengembalikan `isError: true` dengan status `branch_mismatch` dan panduan pilihan berikutnya.

`snapback_list`, `snapback_runs`, `snapback_diff`, dan `snapback_status` bertanda `readOnlyHint: true` dan tidak punya efek samping (tidak mendaftarkan atau memantau proyek); `snapback_restore` bertanda `destructiveHint: true`. Output `diff` dan daftar file di `runs` dibatasi agar hemat konteks. Instruksi MCP menegaskan agent memanggil `begin_run`/`end_run` per tugas (bukan per koneksi), menjelaskan bahwa `undo_run` mencakup semua perubahan selama run termasuk editan manual, dan meminta agent menampilkan daftar file serta konfirmasi user sebelum restore.

Saat klien MCP terhubung, server meng-auto-activate Snapback: memastikan `snapbackd` berjalan lalu memantau folder proyek aktif di latar. Matikan dengan `SNAPBACK_MCP_AUTO_ACTIVATE=0` (nilai `false`, `no`, `off` juga diterima). Root drive, home direktori, dan folder sistem tidak pernah di-auto-watch. Auto-run per koneksi bersifat opt-in lewat `SNAPBACK_MCP_AUTO_RUN=1`: `snapback mcp` membuka satu run saat `initialize` dan menutupnya saat koneksi berakhir/EOF, serta membersihkan auto-run basi (bertanda `Sesi MCP otomatis`) yang tertinggal bila proses sebelumnya dimatikan paksa. Default mati.

Aturan `stdout`: hanya frame JSON-RPC. Semua log (`tracing`) dan error ditulis ke `stderr`. Helper `mcp-config` mendukung 19 klien — Claude Desktop, Claude Code, OpenCode, Cursor, Windsurf, Codex / ChatGPT Desktop (`~/.codex/config.toml`), Hermes Agent, OpenClaw, Google Antigravity Desktop / CLI / IDE (`~/.gemini/config/mcp_config.json`), Gemini CLI, Qwen Code, VS Code / GitHub Copilot, Cline, Kilo Code, Zed, LM Studio, Kiro, Factory Droid, dan Goose — dengan merge JSON/JSON5/TOML/YAML, backup `*.snapback-backup-YYYYMMDD-HHMMSS`, dan sifat idempoten. Contoh lengkap tiap klien ada di [`docs/mcp-configs.md`](docs/mcp-configs.md). Status pratinjau: `akan_ditambahkan` (entri belum ada), `akan_diperbarui` (entri Snapback ada tapi berbeda, mis. path binary lama), `sudah_terpasang`.

## Cara kerja singkat

```
snapback (CLI / MCP / Desktop)  ──IPC lokal──▶  snapbackd  ──▶  SQLite + blob store
                                                    │
                                                    └── notify watcher per project
```

- **IPC**: Named Pipe `snapbackd-<user>` di Windows; Unix domain socket `<data_dir>/run/<endpoint>.sock` di Unix. Pesan berupa satu baris JSON (`DaemonRequest` → `DaemonResponse`, `PROTOCOL_VERSION = 2`). Event streaming memakai request `SubscribeEvents { root_path }` (event: `snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `branch_event_created`, `branch_status_changed`, `snapshot_removed`, `watcher_error`, `projects_changed`).
- **Single instance**: `snapbackd` mengambil lock `<data_dir>/run/daemon.lock` dan menulis `daemon.pid`; socket Unix basi dibersihkan otomatis saat start.
- **Watcher**: default mengabaikan file/folder tersembunyi (termasuk `.git`, `.env`, `.github`) serta hard-ignore `node_modules`, `target`, `dist`, `build`, `__pycache__`, `.snapback`; menghormati `.gitignore`; melewati file > 15 MB; symlink tidak diikuti. Bila opsi **pantau folder tersembunyi** per proyek dinyalakan (`watch --hidden`), file/folder berawalan titik ikut dipindai, `.snapback`/`.snapback-trash` tetap tidak pernah dilacak, dan non-hidden hard-ignore tetap berlaku. Restore tidak pernah menulis atau menghapus path di dalam `.git` (path tersebut dilaporkan di `skipped_files`), sehingga repo Git tidak rusak.
- **Refresh watching**: `watch --refresh` menghentikan watcher proyek (bila ada), memasang ulang watcher dengan preferensi hidden tersimpan, langsung mengambil snapshot perubahan yang terlewat (`source: watcher`), lalu membandingkan observasi branch sebelumnya dengan status Git terkini dan mencatat event branch yang terlewat (`source: git`). `unwatch` menghentikan watcher tetapi menyimpan baseline branch agar refresh berikutnya tetap bisa mendeteksi aksi branch saat tidak dipantau.
- **Snapshot**: manifest `snapshot_files` mencatat `rel_path`, `blob_hash`, `size_bytes`, `is_executable`; tabel `snapshots` punya kolom `label` (catatan manual), `pinned` (disimpan permanen), `git_branch`, `git_head`, dan `deleted_at` (sampah). Perubahan dihitung relatif terhadap snapshot sebelumnya saat `list`/`diff`.
- **Git branch**: integrasi membungkus `git` CLI yang terpasang (`git switch`, `git switch -c`, `git branch`, `git branch -d`), tanpa menulis `.git` langsung dan tanpa `--force`/`-D`. Branch hanya bisa dikelola bila root proyek sama dengan root repo; proyek di subfolder repo hanya baca-saja. Daemon polling ringan (~800 ms) merekam aksi branch saja sebagai `BranchEvent` (baseline awal tidak menghasilkan event).
- **Restore**: `paused` flag per project mencegah feedback loop; file yang ditambahkan setelah target dipindah ke `<data_dir>/trash/<project_id>/<timestamp>/<rel_path>` (tidak dihapus); file yang dikunci editor di-retry 3× dengan jeda 100 ms; mode executable dipulihkan di Unix. Saat `git_branch` snapshot berbeda dari branch aktif, daemon mengembalikan `BranchMismatch` tanpa menyentuh file; klien dapat melanjutkan file saja (`ignore_branch_mismatch`) atau meminta pindah branch (`switch_branch`, yang membuat safety snapshot + event branch lebih dulu).
- **UndoRun**: file yang disentuh = selisih `snap_before` dan `snap_after` milik run; hash disk saat ini dibandingkan dengan `snap_after` untuk mendeteksi konflik; `filter_rel_paths` membatasi undo ke sebagian file.
- **Sampah & purge**: `delete` mengisi `deleted_at` dan tetap menyimpan blob agar bisa dipulihkan; `purge` menghapus snapshot (aktif maupun sampah) beserta blob yatim setelah referensi dilepas. Penghapusan proyek permanen hanya menghapus riwayat/blob Snapback untuk proyek itu; folder proyek di disk tidak pernah dihapus.
- **GC**: default retensi 30 hari dan anggaran 2 GB/proyek; snapshot berlabel (non-safety), snapshot yang disimpan permanen (`pinned`), dan snapshot terbaru selalu dipertahankan; blob yatim dan folder trash yang lebih tua dari masa retensi dihapus. Daemon menjalankan auto-GC berkala (`auto_gc: true`, tiap 3600 dtk).

## Rilis otomatis (GitHub Actions)

- **CI** (`.github/workflows/ci.yml`): di setiap push ke `main`/PR — `cargo test --workspace` + `npm run build` di Ubuntu, dan E2E `scripts/e2e-cli.ps1` di Windows.
- **Release** (`.github/workflows/release.yml`): dipicu tag `v*` (atau manual lewat *Run workflow*). Matriks build:

  | Platform | Runner | Target | Bundel desktop | CLI |
  |---|---|---|---|---|
  | Windows x64 | `windows-latest` | `x86_64-pc-windows-msvc` | installer NSIS | `snapback-cli-windows-x64.zip` |
  | Windows ARM64 | `windows-11-arm` | `aarch64-pc-windows-msvc` | installer NSIS | `snapback-cli-windows-arm64.zip` |
  | Linux x64 | `ubuntu-22.04` | `x86_64-unknown-linux-gnu` | `.deb`, `.AppImage` | `snapback-cli-linux-x64.tar.gz` |
  | macOS arm64 | `macos-15-intel` (cross-compile) | `aarch64-apple-darwin` | `.dmg` | `snapback-cli-macos-arm64.tar.gz` |
  | macOS x64 | `macos-15-intel` | `x86_64-apple-darwin` | `.dmg` | `snapback-cli-macos-x64.tar.gz` |

  Semua aset diunggah ke tab **Releases** pada tag tersebut, beserta `SHA256SUMS.txt`. Installer Windows (NSIS) memakai ikon aplikasi Snapback untuk file setup maupun uninstaller-nya (`bundle.windows.nsis.installerIcon` dan `uninstallerIcon` di `apps/desktop/src-tauri/tauri.conf.json`).

  **Code signing bersifat opsional** dan diaktifkan oleh secret repositori (tanpa secret, artefak tetap dibangun dan diterbitkan tanpa tanda tangan dengan peringatan `::warning::`):
  - Windows (x64 & ARM64): `WINDOWS_CERTIFICATE` (PFX base64), `WINDOWS_CERTIFICATE_PASSWORD`, opsional `WINDOWS_TIMESTAMP_URL` → Authenticode + timestamp, diverifikasi dengan `Get-AuthenticodeSignature`.
  - macOS (arm64 & x64): `APPLE_CERTIFICATE` (`.p12` base64), `APPLE_CERTIFICATE_PASSWORD`, opsional `APPLE_SIGNING_IDENTITY` / `KEYCHAIN_PASSWORD` → `codesign`; notarization + stapling bila salah satu set `APPLE_ID` + `APPLE_PASSWORD` + `APPLE_TEAM_ID` atau `APPLE_API_KEY` + `APPLE_API_ISSUER` + `APPLE_API_KEY_P8` diisi.
  - Semua platform: `GPG_PRIVATE_KEY` (+ opsional `GPG_PASSPHRASE`, `GPG_KEY_ID`) → tanda tangan detached `.asc` untuk setiap aset dan `SHA256SUMS.txt`, plus `SNAPBACK_GPG_PUBLIC_KEY.asc`.

  Panduan penyiapan secret, perintah encoding, verifikasi, dan perilaku saat secret tidak lengkap ada di [`docs/release-signing.md`](docs/release-signing.md). Tanpa `WINDOWS_CERTIFICATE`, installer Windows berstatus `NotSigned` dan SmartScreen dapat menampilkan peringatan *Unknown publisher*; tanpa `APPLE_CERTIFICATE` + notarization, macOS Gatekeeper dapat memblokir aplikasi. Linux (`.deb`/`.AppImage`) tidak memerlukan tanda tangan OS dan cukup diverifikasi dengan `SHA256SUMS.txt` (opsional `.asc` GPG).

- **npm** (`.github/workflows/npm.yml`): dijalankan manual setelah rilis GitHub selesai untuk menerbitkan `@yuwanch3/snapback` beserta lima paket binary platformnya lewat Trusted Publishing (OIDC).

Untuk membuat rilis: `git tag v0.6.3 && git push origin v0.6.3`.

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
├── snapback.db                 # SQLite (projects, snapshots, snapshot_files, agent_runs, branch_events)
├── config.json                 # opsional: EngineConfig (dibuat manual)
├── projects/<project_id>/blobs/<2 hex>/<blake3>   # blob zstd
├── trash/<project_id>/<timestamp>/<rel_path>      # file yang dihapus saat restore
└── run/daemon.lock, daemon.pid, <endpoint>.sock
```

Snapshot yang dihapus ke sampah tetap menyimpan manifest dan blob-nya sampai di-`purge` atau dibersihkan GC; proyek yang dihapus dari Snapback ditandai di database (bukan menghapus folder proyek).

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
| `SNAPBACK_MCP_AUTO_ACTIVATE` | `0` / `false` / `no` / `off` menonaktifkan auto-activation daemon + watch saat klien MCP terhubung |
| `SNAPBACK_MCP_AUTO_RUN` | `1` / `true` / `yes` / `on` mengaktifkan auto-run per koneksi MCP (default mati; buka run saat `initialize`, tutup saat EOF, bersihkan auto-run basi) |
| `RUST_LOG` | Filter log `tracing` (mis. `debug`); selalu ke `stderr` |

## Aplikasi desktop (`apps/desktop`)

Tauri v2 + React 18 + TypeScript + Tailwind. Jendela 1280×800 (minimum 900×640), satu halaman tanpa scroll kecuali daftar snapshot, daftar file, diff, dan isi dialog.

- **Toolbar**: pemilih proyek (radio proyek aktif + bagian proyek terhapus dengan tombol **Pulihkan**, **Tambah folder**, **Berhenti/Salin memantau**, **Hapus proyek dari Snapback…**), tombol branch Git (membuka dialog branch/event), tombol **Segarkan** (refresh watching), toggle **Folder tersembunyi** (persisten per proyek), tombol **"Buat titik aman"**, **"Hubungkan AI"**, dan **"Pengaturan"**.
- **Status bar & dukungan**: status bar paling bawah menampilkan tombol **Dukung developer** (EN: **Support the developer**) di sisi kanan sebelum versi (`Dukung developer · Snapback 0.6.3`). Gayanya sama dengan teks versi (`text-2xs text-muted`), berupa `<button type="button">` tanpa latar dan bingkai, bisa dijangkau dengan Tab, serta bergaris bawah dan berubah ke `text-fg` saat hover/fokus. Klik memanggil command Rust `open_support_page` tanpa parameter yang membuka di browser bawaan (Windows `rundll32 url.dll,FileProtocolHandler`, macOS `open`, Linux `xdg-open`); bila gagal, toast error memuat alamat itu agar bisa disalin.
- **Tray & autostart**: menekan tombol tutup jendela menyembunyikan aplikasi ke system tray; daemon dan watcher tetap berjalan di latar. Proses yang sebelumnya aktif dilanjutkan pemantauannya saat `snapbackd` start. Aplikasi otomatis terdaftar autostart tersembunyi saat sign-in pertama kali (default aktif); **Pengaturan** punya toggle autostart yang menghormati pilihan pengguna (tidak ditimpa ulang di peluncuran berikutnya).
- **Sidebar rel waktu**: tab **Semua / Disimpan / Sampah**, snapshot dikelompokkan per hari dari yang terbaru; setiap grup hari bisa diciutkan/dibentangkan; pengguna dapat menambah pemisah rentang waktu bernama (jam mulai/selesai presisi menit, rentang tumpang tindih ditolak) yang tampil sebagai grup bernama dan juga bisa diciutkan; preferensi `{collapsed, ranges}` disimpan di `localStorage` dengan kunci per proyek (`snapback.timeline.v1.<projectKey>`); nama rentang kosong memakai label default yang mengikuti bahasa aktif. Titik terpilih terisi, baris di atasnya diberi tanda `↺ akan dibatalkan`, snapshot berbintang dan berlabel tampil dengan judulnya; tab Sampah menampilkan checkpoint terhapus beserta waktu penghapusan; navigasi panah Atas/Bawah.
- **Panel detail**: header (judul, waktu, sumber, branch Git + commit singkat, tombol **Simpan** bintang, **Beri nama**, **Hapus** ke sampah, dan **Kembali ke titik ini** / **Pulihkan n file**), tab **File berubah** (diff per baris, file biner, perubahan mode, diff terpotong) dan **Sesi agent** (penuh, per file, atau per subagent; konflik dan peringatan agent aktif ditangani lewat dialog). Tab Sampah punya tampilan serupa dengan tombol **Pulihkan dari sampah** dan **Hapus permanen**.
- **Dialog**: hasil pemulihan dengan jumlah file + **Salin pesan untuk AI**, konflik (`Tetap timpa`), peringatan agent aktif, peringatan beda branch (pulihkan file saja atau pindah ke branch snapshot), branch (daftar/buat/pindah/hapus aman + tab event timeline), hapus checkpoint permanen, hapus proyek dari Snapback (pindah ke sampah atau permanen dengan konfirmasi), ubah nama, pengaturan (tema, bahasa, autostart, buka folder data, bersihkan riwayat), dan **Hubungkan AI** (status config MCP 19 klien, lihat entri, pasang/perbarui, plus catatan tool MCP dan auto-run sesi).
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

Command Tauri yang dipakai frontend (`apps/desktop/src/api.ts` → `src-tauri/src/lib.rs`): `bootstrap`, `list_projects`, `ensure_project`, `watch_project`, `unwatch_project`, `refresh_watch`, `set_watch_hidden`, `list_snapshots`, `list_runs`, `snapshot_diff`, `set_snapshot_pinned`, `set_snapshot_label`, `create_checkpoint`, `restore`, `gc`, `mcp_plan`, `mcp_install`, `set_autostart`, `hide_to_tray`, `open_data_dir`, `open_support_page`, `list_branches`, `list_branch_events`, `create_branch`, `switch_branch`, `delete_branch`, `list_trashed_snapshots`, `trash_snapshot`, `restore_trashed_snapshot`, `purge_snapshot`, `remove_project`, `restore_project`. Event daemon (`snapshot_created`, `snapshot_updated`, `run_started`, `run_ended`, `restore_completed`, `branch_event_created`, `branch_status_changed`, `snapshot_removed`, `watcher_error`, `projects_changed`) diteruskan ke frontend lewat event Tauri `snapback://event`.

## Pengujian

```bash
cargo test --workspace       # 92 test (41 unit CLI + 2 integrasi daemon --stop + 9 integrasi MCP + 3 unit protocol + 12 unit core + 24 integrasi core + 1 integrasi shutdown daemon)
cd apps/desktop && npm run build
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\e2e-cli.ps1   # E2E CLI + daemon (Windows)
```

Cakupan E2E (`scripts\e2e-cli.ps1`, 230 pemeriksaan): watch + checkpoint, deteksi perubahan, watcher otomatis, list + diff, `pin` / `unpin` / `label` (termasuk `--clear`), restore penuh (safety snapshot, trash, file sensitif utuh), peringatan edit aktif (exit 3), restore selektif `--files`, `run` + undo run + konflik (exit 2) + `--force`, hook subagent + undo sebagian file, GC, status, dan helper `mcp-config` (deteksi, pratinjau tanpa menulis, backup, merge yang mempertahankan config user, idempoten, TOML Codex, penolakan client tak dikenal). Ditambah uji branch Git (create/switch/delete aman, event timeline, deteksi aksi Git eksternal, mismatch restore + `--ignore-branch` / `--switch-branch`), sampah checkpoint (delete/trash list/restore/purge, `--permanent --yes`), hapus proyek dari Snapback (soft/permanent/restore, file proyek tetap aman), helper MCP untuk Antigravity/Hermes/OpenClaw/Goose (19 klien total), serta folder tersembunyi + refresh watching (`.github`/`.git`/`.env` hanya saat `--hidden`, `.snapback` selalu dikecualikan, restore melewati `.git`, `watch --refresh` mengambil perubahan terlewat dan mencatat event branch `source: git`). Uji MCP ada di `crates/snapback-cli/tests/mcp_tests.rs`.

Hasil verifikasi terakhir di mesin pengembangan (Windows, target `x86_64-pc-windows-gnu`):

| Pemeriksaan | Hasil |
|---|---|
| `cargo test --workspace` | 92 lulus, 0 gagal (v0.6.3): 41 unit CLI + 2 integrasi daemon `--stop` + 9 integrasi MCP + 3 unit protocol + 12 unit core + 24 integrasi core + 1 integrasi shutdown daemon |
| `scripts\e2e-cli.ps1` | 230/230 lulus pada v0.6.2 (branch Git, sampah/purge, hapus proyek, 19 klien MCP, folder tersembunyi + refresh watcher) |
| `npm run build` di `apps/desktop` | lulus (`tsc --noEmit` bersih + `vite build`, v0.6.3) |
| `cargo check` shell Tauri (`apps/desktop/src-tauri`, toolchain GNU) | lulus (v0.6.3, `Cargo.lock` ikut diperbarui) |
| Uji lokal kemasan npm (`npm/build.mjs` dengan aset tiruan `linux-x64`, `snapback.js`, `node --check`) | lulus pada v0.6.2: paket utama 0.6.2 + `optionalDependencies`, ekstrak `tar.gz` + `chmod`, wrapper meneruskan argumen/exit code dan menampilkan pesan saat paket platform hilang; publikasi npm belum dijalankan (menunggu langkah pemilik akun) |
| Uji PTY menu CLI (ID/EN, 100x34 dan 60x20) | lulus pada v0.6.0: baris **Dukung developer** / **Support the developer** tampil redup di atas **Keluar/Quit**, |
| YAML workflow rilis | valid (job `build` + `release`); `.github/workflows/npm.yml` valid (input `tag`, `id-token: write`, 5 langkah) |
| Harness uji UI desktop (mock Tauri + Chrome CDP) | 463 check lulus, 0 gagal untuk v0.5.0 (dialog Branch & Hapus proyek; EN/ID, terang/gelap); tidak dijalankan ulang untuk v0.6.3 |
| Pemeriksaan visual screenshot | 24 screenshot v0.5.0 ditinjau (tab Daftar, Aktivitas, konfirmasi hapus, form branch baru, keadaan non-repo/subfolder/kosong/HEAD terlepas, dialog Hapus proyek) |
| Bundel installer lokal (`npx tauri build --debug --bundles nsis --no-sign`, toolchain GNU) | terakhir diverifikasi pada v0.3.0 (`Snapback_0.3.0_x64-setup.exe`, 58,59 MiB; ikon setup identik dengan ikon `snapback-desktop.exe`); v0.6.3 belum dibundel ulang di mesin ini (installer dibangun oleh workflow rilis) |

## Batasan yang diketahui

- Verifikasi end-to-end di repo ini dijalankan di Windows. Jalur Unix (Unix domain socket, mode executable) sudah diimplementasikan dan diuji di unit test, tetapi belum dijalankan end-to-end di mesin Unix.
- Ringkasan bahasa manusia bersifat heuristik deterministik berbasis pola path — bukan pemahaman semantik kode.
- `UndoRun` mengandalkan `snap_before`/`snap_after` yang direkam Snapback; perubahan yang terjadi di luar jendela run tidak bisa diatribusikan ke subagent.
- Helper `mcp-config` menulis ke lokasi config standar per client; untuk client di luar daftar, salin contoh di `docs/mcp-configs.md`.
- Aplikasi desktop Tauri memerlukan toolchain WebView2 (Windows) / WebKitGTK (Linux) untuk dibangun; lihat bagian *Aplikasi desktop*. Sudah diverifikasi di mesin ini untuk v0.6.3: `cargo test --workspace` 92/92 lulus, `npm run build` lulus, dan `cargo check` shell Tauri (`apps/desktop/src-tauri`) lulus. Verifikasi v0.6.2 sebelumnya: `scripts\e2e-cli.ps1` 230/230 lulus dan uji lokal kemasan npm (`npm/build.mjs` + wrapper) lulus. Uji PTY menu dukungan CLI lulus pada v0.6.0 (ID/EN, layar kecil, browser gagal, `Esc` kembali). Harness UI khusus dialog v0.5.0 (mock Tauri + Chrome CDP) lulus 463 check dengan 24 screenshot yang ditinjau (tidak dijalankan ulang untuk v0.6.3). Bundel installer NSIS lokal (`Snapback_0.3.0_x64-setup.exe`) belum dibuat ulang untuk v0.6.3; installer rilis dibangun oleh workflow rilis. Pemasangan npm di Linux/macOS dan publikasi paket ke npm belum dijalankan di mesin ini (dipublikasikan lewat workflow `npm.yml` setelah Trusted Publishing diatur pemilik akun). Installer rilis ditandatangani hanya bila secret signing diisi; tanpa itu Windows SmartScreen dapat menampilkan peringatan *Unknown publisher* (installer berstatus `NotSigned`), macOS Gatekeeper dapat memblokir aplikasi, sedangkan Linux tidak memerlukan tanda tangan OS (lihat [`docs/release-signing.md`](docs/release-signing.md)). Library Tauri memakai `crate-type = ["staticlib", "rlib"]` (tanpa `cdylib`) agar bisa ditautkan dengan GNU ld di Windows.
- `session-snapback.json` di root hanyalah arsip export session OpenCode dan tidak dibaca oleh Snapback.

## Lisensi

MIT.
