# MASTER PROMPT: Bangun "Snapback" — Local-First Time Machine untuk Vibe Coding & Multi-Agent AI

Bertindaklah sebagai Principal Rust Systems Engineer & Cross-Platform Desktop Architect. Tugasmu adalah merancang, membangun, dan menguji project open source bernama **Snapback** dari nol hingga siap pakai secara bertahap.

---

## 1. Latar Belakang & Masalah yang Diselesaikan

Di era *vibe coding* dan AI coding agents (seperti Codex, Claude Code, Antigravity, OpenCode, OpenClaw, Hermes, Claude Desktop, ChatGPT/Codex App, dll.), muncul masalah nyata bagi semua kalangan — mulai dari orang awam/vibe coder hingga developer senior:

1. **Git terlalu rumit untuk non-developer & pemula:** Banyak vibe coder membiarkan AI mengedit banyak file, lalu proyek rusak dan mereka tidak tahu cara mengembalikannya ke kondisi aman.
2. **AI mengedit banyak file secara cepat & beruntun:** Satu prompt dapat memicu 5–20 perubahan file dalam hitungan detik, sering kali sebelum developer sempat melakukan `git commit`.
3. **Subagent & edit paralel mencampur perubahan:** AI agent modern menjalankan beberapa subagent secara paralel (misal satu merapikan backend, satu merombak UI). Jika salah satu subagent merusak kode, undo penuh akan ikut menghapus hasil kerja subagent lain yang sebenarnya sudah benar.
4. **Vendor lock-in & privasi:** Ekosistem AI agent berkembang cepat (CLI maupun aplikasi native desktop). User membutuhkan satu lapisan *safety net* universal yang **100% lokal, offline, tanpa API key, super ringan, dan lintas platform (macOS, Windows, Linux)**.

---

## 2. Solusi & Visi Produk

**Snapback** adalah aplikasi **"Time Machine" lokal khusus untuk proyek di era AI**.

* **Pengalaman untuk orang awam / vibe coder:** Antarmuka desktop ringan di *system tray* berisi slider timeline, ringkasan perubahan dalam bahasa manusia (bukan diff teknis yang membingungkan), dan satu tombol aman **"Balikin ke titik ini"**.
* **Pengalaman untuk power user & developer:** CLI cepat, MCP Server, wrapper universal (`snapback run -- <agent>`), lifecycle hooks, dukungan hierarki **Session / Subagent Runs**, serta **Selective / Scoped Undo** ("batalkan perubahan subagent ini saja" atau pilih file tertentu) lengkap dengan deteksi konflik.
* **Prinsip wajib:** Zero-friction, 100% local-first, irit RAM/CPU, satu binary utama untuk core/daemon/CLI + bundle GUI ringan via Tauri.

---

## 3. Arsitektur Sistem: Daemon-First (Satu Otak, Banyak Adapter)

Jangan campur logika inti ke dalam GUI, dan jangan biarkan beberapa proses membuka SQLite atau file watcher bersamaan (rawan *DB lock* dan snapshot ganda). Gunakan arsitektur **Client–Server Lokal**:

1. **Local Background Daemon (`snapbackd`):**
   * Satu-satunya proses yang memegang file watcher, `BlobStore`, koneksi write SQLite, dan state per-project (disimpan dalam `HashMap<ProjectId, ProjectState>`, **bukan** state global agar mendukung banyak project/agent sekaligus).
   * Mendengarkan request dari seluruh klien melalui **Local IPC** (Unix Domain Socket di macOS/Linux, Named Pipe di Windows) dengan protokol NDJSON / JSON-RPC.
   * Mendukung mekanisme *auto-start* jika klien memanggil saat daemon belum berjalan.
2. **Thin Clients (semua berbicara ke `snapbackd` lewat protokol IPC yang sama):**
   * **Tauri Desktop App** (System Tray + Timeline UI).
   * **CLI (`snapback`)** untuk kontrol manual, wrapper sesi agent, dan hook.
   * **MCP Server (`snapback mcp`)** via stdio JSON-RPC (tidak menyentuh SQLite langsung, hanya meneruskan ke `snapbackd`).

### Strategi 3 Lapisan Integrasi Universal (CLI Agents & Native Desktop Apps)

Agar kompatibel dengan seluruh AI agent (Codex, Claude Code, Antigravity CLI, OpenCode, OpenClaw, Hermes, Claude Desktop, ChatGPT/Codex App, Antigravity App, dan agent baru di masa depan) tanpa hardcode plugin per vendor:

1. **Lapis 1 — Passive Watcher (Zero-Setup):**
   * `snapbackd` memantau folder project di background dan mengelompokkan rentetan edit AI menjadi 1 snapshot utuh menggunakan *Smart Burst Debouncer*. Langsung berjalan untuk semua CLI & Native App tanpa konfigurasi apa pun.
2. **Lapis 2 — MCP Server (`snapback mcp`):**
   * Mengekspos tool standar via Model Context Protocol (stdio) agar Native App (Claude Desktop, Antigravity, dll.) dan CLI agent yang mendukung MCP dapat memanggil:
     * `snapback_checkpoint(project_path, reason)`
     * `snapback_begin_run(project_path, actor, task_summary, parent_run_id?)`
     * `snapback_end_run(run_id)`
     * `snapback_list(project_path, limit)`
     * `snapback_restore(project_path, snapshot_id, scope?)`
   * Menghasilkan snapshot dengan konteks/alasan asli dari prompt AI serta mengembalikan daftar file yang berubah ke konteks AI saat rollback dipicu lewat MCP.
3. **Lapis 3 — CLI Wrapper & Lifecycle Hooks:**
   * **Wrapper Universal:** `snapback run -- <program> [args...]` (misal `snapback run -- opencode`, `snapback run -- codex`, `snapback run -- claude`). Otomatis memastikan project dipantau, mengambil checkpoint pembuka, meneruskan TTY/stdin/stdout/stderr penuh agar tampilan TUI agent tidak rusak, serta menyuntikkan environment variable `SNAPBACK_SESSION_ID` agar seluruh child process / subagent / hook mewarisi ID sesi yang sama.
   * **Lifecycle Hooks:** `snapback checkpoint --source <actor> --reason "<text>"` dan `snapback hook --event <subagent-start|subagent-end> --actor <name>` dengan waktu startup super cepat (target di bawah belasan milidetik).
4. **Dukungan Subagent & Fallback:**
   * Mendukung pencatatan hierarki `Main Agent -> Subagent Runs` (`parent_run_id`).
   * Jika agent/subagent tidak mengirim sinyal MCP/hook (misal native app tertutup), Snapback tetap mengelompokkan file berubah berdasarkan direktori/modul di UI sebagai fallback agar user tetap bisa melakukan undo parsial per folder/file.
   * *(Tahap lanjut / v0.3+)* Deteksi `.git/worktrees/` untuk memantau subagent yang bekerja di git worktree terpisah.

---

## 4. Tech Stack & Ekosistem Crate

### Backend & Core (Rust — Cargo Workspace)
* **Language:** Rust (edition terbaru yang stabil).
* **Async Runtime:** `tokio`
* **File Watching:** `notify`
* **Gitignore & Filtering:** `ignore`
* **Content Hashing (Deduplikasi):** `blake3`
* **Compression:** `zstd`
* **Metadata Database:** `rusqlite` (dengan `bundled` feature agar tidak butuh instalasi SQLite di OS user)
* **Serialization:** `serde`, `serde_json`
* **Local IPC Cross-Platform:** `interprocess` (Unix Domain Socket & Windows Named Pipe)
* **CLI Parser:** `clap` (derive)
* **ID & Waktu:** `uuid`, `chrono` (atau timestamp Unix integer)
* **Error & Logging:** `thiserror`, `anyhow`, `tracing`, `tracing-subscriber`
* **Path standar OS:** `directories` (untuk lokasi penyimpanan data aplikasi di luar folder project)

### Desktop App & Frontend
* **Desktop Framework:** **Tauri v2** (WebView bawaan OS, ukuran bundle kecil, RAM idle ringan, dukungan system tray & native events)
* **Frontend:** **React + TypeScript + Vite + Tailwind CSS**
* **Komunikasi:** Tauri `invoke` commands + real-time push events (`emit` / `listen`) yang diteruskan dari `snapbackd` (tanpa polling agresif).

---

## 5. Struktur Repository (Cargo Workspace)

```text
snapback/
├── Cargo.toml                     # Root workspace
├── SPEC.md                        # Dokumen spesifikasi ini
├── crates/
│   ├── snapback-protocol/         # Shared IPC types: DaemonRequest, DaemonResponse, RestoreScope, Events
│   ├── snapback-core/             # Core engine (pure library, zero GUI dependency)
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── config.rs          # Ignore rules, max file size, debounce timings
│   │       ├── storage.rs         # CAS BlobStore (blake3 + zstd + atomic writes)
│   │       ├── db.rs              # SQLite migrations, queries (projects, agent_runs, snapshots, snapshot_files)
│   │       ├── watcher.rs         # notify + ignore filter + Smart Burst Debouncer
│   │       ├── summary.rs         # Offline deterministic plain-language summary generator
│   │       └── restore.rs         # Full restore, OnlyFiles, UndoRun, conflict detection, safety backup
│   ├── snapback-daemon/           # Background service `snapbackd` + Local IPC server + per-project manager
│   └── snapback-cli/              # Single CLI binary: daemon, watch, list, checkpoint, restore, run, hook, mcp
└── apps/
    └── desktop/
        ├── src-tauri/             # Thin Tauri v2 wrapper (system tray, IPC bridge to snapbackd, MCP config helper)
        └── src/                   # React + TypeScript + Tailwind UI
```

---

## 6. Spesifikasi Data, Storage, & Protokol

### A. Lokasi Penyimpanan (AI-Safe)
* Simpan seluruh data Snapback **di luar folder project** (misal `~/.snapback/` atau direktori data aplikasi OS via `directories`: `projects/<project_id>/blobs/` dan `snapback.db`).
* **Alasan:** Tidak mengotori `.git` user dan tidak ikut terhapus bila AI agent tidak sengaja menjalankan perintah penghapusan di dalam folder project.

### B. Content-Addressable Storage (`BlobStore`)
* Hash isi file menggunakan `blake3`.
* Pecah direktori berdasarkan 2 karakter pertama hash (`blobs/<hash[0..2]>/<hash>`).
* Jika file blob sudah ada, skip penulisan (*instant deduplication*).
* Kompresi dengan `zstd` level 3.
* **Atomic Write Wajib:** Tulis ke file sementara `.tmp` di direktori yang sama, panggil `sync_all()`, lalu `fs::rename` ke path final agar tidak pernah terjadi blob korup jika listrik/laptop mati mendadak.

### C. Skema SQLite (`db.rs`)

```sql
CREATE TABLE IF NOT EXISTS projects (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    root_path   TEXT NOT NULL UNIQUE,
    created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_runs (
    id             TEXT PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_run_id  TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
    actor          TEXT NOT NULL,        -- contoh: "opencode", "opencode/ui-fixer", "mcp:claude-desktop"
    task_summary   TEXT,
    started_at     INTEGER NOT NULL,
    ended_at       INTEGER               -- NULL saat masih aktif
);

CREATE TABLE IF NOT EXISTS snapshots (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id       TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    run_id           TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
    created_at       INTEGER NOT NULL,
    source           TEXT NOT NULL,      -- "watcher", "cli:codex", "mcp:claude-desktop", "manual", "safety"
    label            TEXT,
    summary          TEXT NOT NULL,
    changed_count    INTEGER NOT NULL,
    is_safety_backup INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS snapshot_files (
    snapshot_id  INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    rel_path     TEXT NOT NULL,
    blob_hash    TEXT NOT NULL,
    size_bytes   INTEGER NOT NULL,
    PRIMARY KEY (snapshot_id, rel_path)
);

CREATE INDEX IF NOT EXISTS idx_snapshots_project_time ON snapshots(project_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_agent_runs_project ON agent_runs(project_id, started_at DESC);
```

### D. Protokol IPC (`snapback-protocol`)
Minimal mendukung tipe-tipe berikut (serialisasi JSON via `serde`):
* `RestoreScope`: `FullProject`, `OnlyFiles { rel_paths: Vec<PathBuf> }`, `UndoRun { run_id: String }`.
* `DaemonRequest`:
  * `Ping`
  * `WatchProject { root_path }` / `UnwatchProject { root_path }` / `ListProjects`
  * `CreateCheckpoint { root_path, source, label, run_id }`
  * `BeginRun { root_path, parent_run_id, actor, task_summary }`
  * `EndRun { run_id }`
  * `SetActiveAgent { root_path, agent_name }`
  * `ListSnapshots { root_path, limit }`
  * `GetSnapshotDiff { root_path, snapshot_id }`
  * `Restore { root_path, target_snapshot_id, scope, force_overwrite_conflicts }`
* `DaemonResponse`: `Ok { data }`, `Conflict { conflicts: Vec<ConflictFile> }`, `ActiveEditWarning { last_activity_ms }`, `Err { message }`.

---

## 7. Aturan Keamanan, Reliabilitas, & Edge Cases (WAJIB DIPATUHI)

1. **Smart Burst Debouncer (`watcher.rs`):**
   * Gunakan `quiet_period` ~2,5 detik setelah event terakhir dan `max_wait` ~10 detik agar gelombang edit AI tergabung rapi menjadi 1 snapshot tanpa *infinite waiting*.
2. **Hard-Ignore + `.gitignore` + Batas Ukuran File:**
   * Selalu abaikan direktori build/cache/VCS: `.git`, `node_modules`, `target`, `.next`, `dist`, `build`, `__pycache__`, `.venv`, `.snapback`.
   * Hormati `.gitignore` milik project menggunakan crate `ignore`.
   * Lewati file biner raksasa di atas batas default (misal 15 MB, dapat dikonfigurasi) agar disk tidak membengkak oleh video, model AI lokal, atau database lokal.
3. **Auto Safety Snapshot Sebelum Restore:**
   * Sebelum menimpa file apa pun saat restore, sistem **wajib** membuat snapshot kondisi disk saat ini dengan `is_safety_backup = 1`. User tidak boleh pernah kehilangan progres karena salah klik rollback.
4. **Anti Feedback-Loop Watcher:**
   * Setiap project memiliki `paused: Arc<AtomicBool>`. Saat restore berjalan: set `paused = true`, jalankan restore, tunggu ~300 ms agar sisa event OS mereda, lalu set `paused = false`.
5. **Path Traversal Guard:**
   * Validasi ketat seluruh `rel_path` sebelum tulis/hapus (tolak path absolut atau komponen `..` yang keluar dari `root_path`).
6. **Jangan Hapus File Tak Terlacak Secara Membabi Buta:**
   * Saat restore, file sensitif/lokal yang tidak pernah terlacak Snapback (misal `.env`, `node_modules`, kredensial lokal) **tidak boleh ikut terhapus**. Hanya file yang tercatat dibuat setelah target snapshot yang dipindahkan ke trash internal / dihapus secara aman.
7. **Algoritma `UndoRun` & Deteksi Konflik Subagent:**
   * Bandingkan `snap_before` (sebelum run) dan `snap_after` (akhir run) untuk menemukan file yang disentuh subagent tersebut.
   * Cek hash file di disk saat ini vs hash di `snap_after`. Jika berbeda (berarti subagent lain atau user sudah mengubah file itu sesudahnya) dan `force_overwrite_conflicts == false`, hentikan operasi dan kembalikan daftar konflik ke klien agar user bisa memilih timpa atau lewati.
8. **Peringatan Agent Masih Aktif Menulis:**
   * Jika watcher mencatat aktivitas tulis dalam 3 detik terakhir saat user meminta restore, kembalikan peringatan agar hasil restore tidak langsung tertimpa oleh AI yang masih streaming edit.
9. **Kompatibilitas Windows (File Lock Retry):**
   * Saat menulis file waktu restore, terapkan retry ringan (3x dengan jeda 100 ms) dan pesan error ramah jika file sedang dikunci oleh editor/dev server.

---

## 8. Mesin Ringkasan Bahasa Manusia (100% Offline, Tanpa LLM)

Di `summary.rs`, buat generator ringkasan deterministik yang memetakan pola path file berubah ke kategori ramah awam (contoh: komponen UI `*.tsx/*.vue/*.svelte`, styling `*.css/tailwind*`, dependency `package.json/Cargo.toml`, backend `api/*/routes/*`, pengujian `*.test.*`, dokumentasi `*.md`), lalu menyusunnya menjadi satu kalimat ringkas seperti:
> *"Mengubah 2 file tampilan UI, menambah 1 file baru, dan memperbarui daftar library."*

---

## 9. Desain UX/UI Frontend (`apps/desktop`)

Prinsip UI: **sederhana untuk orang awam di tampilan awal, presisi untuk power user saat diperluas.**

1. **System Tray Popover + Mode Window:** Ringkas, cepat dibuka saat panik, mendukung drag-and-drop folder untuk mulai memantau project baru.
2. **Tampilan Default (Simple Mode):**
   * Pemilih project aktif di bagian atas + indikator status aktif (`Watching` / `Agent active`).
   * Slider timeline horizontal atau daftar waktu kronologis yang mudah di-scrub.
   * Kartu ringkasan menampilkan jam (*"14:22 — 8 menit lalu"*), kalimat ringkasan bahasa awam, badge file (`+ Baru`, `~ Diubah`, `- Dihapus`), dan tombol utama **"Balikin ke Titik Ini"**.
3. **Tampilan Diperluas (Subagent & Selective Undo):**
   * Klik kartu sesi untuk membuka daftar subagent di dalamnya (misal `opencode/backend-api`, `opencode/ui-fixer`) dengan tombol **"Batalkan bagian ini saja"** serta checkbox file individual.
   * Modal penyelesaian konflik yang jelas jika terjadi tabrakan edit antar subagent.
4. **Fitur Kecil Bernilai Tinggi:**
   * **Tombol "Copy pesan untuk AI"** setelah restore (menyalin kalimat konteks siap paste ke chat AI agar konteks AI sinkron dengan file terbaru di disk).
   * **Asisten Koneksi MCP 1-Klik:** Mendeteksi file konfigurasi AI agent umum di mesin user dan menawarkan penambahan entri `snapback mcp` secara aman (wajib membuat backup file config asli sebelum menulis dan melakukan JSON merge tanpa menghapus konfigurasi user yang sudah ada).

---

## 9B. Addendum Teknis (Detail Produksi Wajib)

1. **Spesifikasi Ketat MCP Server (`snapback mcp`):**
   * Transport menggunakan `stdio` (JSON-RPC 2.0, 1 pesan per baris / framing standar MCP).
   * **Aturan wajib:** Seluruh output logging (`tracing`) pada subcommand `mcp` HARUS diarahkan ke `stderr`. Jangan pernah mencetak teks/log apa pun ke `stdout` selain payload JSON-RPC MCP.
   * Wajib mendukung handshake & metode standar: `initialize`, `notifications/initialized`, `tools/list`, `tools/call`, serta mengembalikan error JSON-RPC yang jelas jika `snapbackd` gagal dijangkau atau `project_path` tidak valid.
   * Sertakan contoh file konfigurasi siap pakai (`docs/mcp-configs.md`) untuk Claude Desktop dan CLI agent umum.

2. **Daemon Lifecycle, Stale Socket, & Event Streaming:**
   * Tambahkan request `SubscribeEvents { root_path: Option<PathBuf> }` di `snapback-protocol` agar Tauri UI menerima push event real-time (`SnapshotCreated`, `RunStarted`, `RunEnded`, `RestoreCompleted`, `WatcherError`) lewat koneksi IPC persisten tanpa polling.
   * Simpan file PID/lock di direktori data Snapback; saat `snapbackd` start dan menemukan file socket bekas yang sudah mati (*stale socket* setelah crash), bersihkan otomatis lalu bind ulang dengan aman.

3. **Retensi Snapshot & Garbage Collection (`gc.rs`):**
   * Tambahkan mekanisme pruning yang dapat dikonfigurasi (misal default simpan riwayat 30 hari terakhir atau maksimal ~2 GB per project, selalu pertahankan snapshot yang diberi label manual oleh user).
   * Sediakan perintah `snapback gc` (dan jadwal otomatis ringan di daemon) untuk menghapus file blob yatim di `BlobStore` yang tidak lagi dirujuk oleh baris mana pun di `snapshot_files`.

4. **Penanganan Symlink, File Mode, & Binary Diff:**
   * **Symlink:** Jangan pernah *follow symlink* saat scanning maupun restore (abaikan atau catat sebagai metadata non-follow) untuk mencegah infinite loop dan akses file di luar `root_path`.
   * **File Permissions (Unix):** Tambahkan kolom opsional `is_executable INTEGER NOT NULL DEFAULT 0` pada `snapshot_files` agar script `.sh` atau file executable tidak kehilangan izin eksekusinya setelah restore di macOS/Linux.
   * **Text Diff vs Binary:** Gunakan crate `similar` di `snapback-core` untuk menghasilkan diff per baris pada `GetSnapshotDiff`, namun deteksi file biner (misal cek byte `0x00` pada 8 KB pertama) dan kembalikan label `"Binary file changed"` tanpa memuat isinya ke UI.

5. **Distribusi User Awam (Tauri Sidecar & Auto-Start):**
   * Konfigurasikan aplikasi Tauri (`apps/desktop`) agar membundel binary `snapback` sebagai Tauri `externalBin` (sidecar), sehingga user awam cukup menginstall 1 aplikasi desktop dan langsung mendapatkan daemon + MCP server tanpa setup terminal tambahan.
   * Sediakan toggle opsional *"Jalankan saat komputer menyala"* di pengaturan desktop app.

---

## 10. Rencana Eksekusi Bertahap (Kerjakan Berurutan!)

Jangan membangun semuanya sekaligus dalam satu langkah besar. Kerjakan secara disiplin fase demi fase, dan pastikan setiap fase **terkompilasi bersih (`cargo check`) dan lulus unit/integration test (`cargo test`)** sebelum lanjut ke fase berikutnya:

* **Fase 1 — Foundation & Core Engine:**
  Setup Cargo workspace + `snapback-protocol` + `snapback-core` (`storage.rs`, `db.rs`, `summary.rs`, `watcher.rs`, `restore.rs` termasuk `FullProject`, `OnlyFiles`, `UndoRun`, safety backup, conflict detection). Tulis automated test lengkap (termasuk tes skenario 2 subagent paralel mengedit file berbeda & file sama, tes anti feedback-loop, tes `.env` tidak terhapus).
* **Fase 2 — Daemon IPC & CLI:**
  Implementasikan `snapback-daemon` (IPC server lintas OS + per-project state + auto-start) dan `snapback-cli` (`daemon`, `watch`, `list`, `checkpoint`, `restore`, `run -- <cmd>`, `hook`). Pastikan skenario end-to-end CLI berjalan mulus.
* **Fase 3 — MCP Server:**
  Implementasikan subcommand `snapback mcp` berbasis stdio JSON-RPC yang meneruskan tool calls ke `snapbackd`, lengkap dengan test protokol MCP dan contoh konfigurasi untuk Claude Desktop & CLI agents.
* **Fase 4 — Tauri Desktop App & UI:**
  Bangun `apps/desktop` (Tauri v2 + React + TypeScript + Tailwind) berisi system tray, timeline slider, kartu ringkasan awam, tampilan expand subagent + selective undo, modal konflik, tombol "Copy pesan untuk AI", dan helper konfigurasi MCP.

---

## Instruksi Kerja untukmu (AI Agent)

1. Mulai dari **Fase 1** terlebih dahulu.
2. Sebelum menulis kode, sajikan rencana singkat file apa saja yang akan kamu buat pada Fase 1 serta daftar versi crate yang kamu gunakan.
3. Jaga kode tetap idiomatik, modular, bebas `unwrap()` di jalur runtime kritis, dan aman terhadap path traversal maupun race condition.
4. Setelah menyelesaikan Fase 1, jalankan `cargo test` dan laporkan hasilnya sebelum melanjutkan ke Fase 2.