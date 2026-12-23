<#
.SYNOPSIS
  End-to-end verification of the Snapback CLI + daemon (Fase 2) against real
  binaries in an isolated data dir and IPC endpoint.

.DESCRIPTION
  Runs a full scenario: watch, manual + automatic (watcher) snapshots, list,
  diff, pin/unpin/label, full/selective restore, trash, active-edit warning
  (exit 3), undo run + conflict (exit 2) + force, subagent hooks with partial
  undo, GC, status, and the 1-click MCP config helper in a sandboxed config
  root.

  Usage (from the repo root, after `cargo build --workspace`):
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\e2e-cli.ps1
#>
param(
    [string]$SnapbackBin = (Join-Path $PSScriptRoot '..\target\debug\snapback.exe'),
    [switch]$KeepTemp
)

$ErrorActionPreference = 'Stop'
$script:Passed = 0

function Check {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "GAGAL: $Message" }
    $script:Passed++
    Write-Host ("  ok  {0}" -f $Message) -ForegroundColor DarkGreen
}

function Section([string]$Title) {
    Write-Host ""
    Write-Host ("== {0} ==" -f $Title) -ForegroundColor Cyan
}

function ConvertTo-QuotedArg {
    param([string]$Arg)
    if ($Arg.Length -eq 0) { return '""' }
    if ($Arg -notmatch '[\s"]') { return $Arg }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append([char]'"')
    $backslashes = 0
    foreach ($ch in $Arg.ToCharArray()) {
        if ($ch -eq [char]'\') { $backslashes++; continue }
        if ($ch -eq [char]'"') {
            [void]$sb.Append([char]'\', $backslashes * 2 + 1)
            [void]$sb.Append([char]'"')
            $backslashes = 0
            continue
        }
        if ($backslashes -gt 0) {
            [void]$sb.Append([char]'\', $backslashes)
            $backslashes = 0
        }
        [void]$sb.Append($ch)
    }
    if ($backslashes -gt 0) { [void]$sb.Append([char]'\', $backslashes * 2) }
    [void]$sb.Append([char]'"')
    return $sb.ToString()
}

function Invoke-Snap {
    param([string[]]$SnapArgs, [hashtable]$ExtraEnv = @{})
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $script:SnapbackBin
    $psi.Arguments = (($SnapArgs | ForEach-Object { ConvertTo-QuotedArg ([string]$_) }) -join ' ')
    $psi.WorkingDirectory = $script:Project
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['SNAPBACK_DATA_DIR'] = $script:DataDir
    $psi.EnvironmentVariables['SNAPBACK_IPC_NAME'] = $script:IpcName
    foreach ($name in @('SNAPBACK_RUN_ID', 'SNAPBACK_SESSION_ID', 'SNAPBACK_DAEMON_BIN', 'SNAPBACK_BIN', 'RUST_LOG', 'SNAPBACK_MCP_CONFIG_ROOT', 'SNAPBACK_MCP_COMMAND')) {
        [void]$psi.EnvironmentVariables.Remove($name)
    }
    foreach ($key in $ExtraEnv.Keys) { $psi.EnvironmentVariables[$key] = [string]$ExtraEnv[$key] }
    $proc = [System.Diagnostics.Process]::Start($psi)
    $out = $proc.StandardOutput.ReadToEnd()
    $err = $proc.StandardError.ReadToEnd()
    $proc.WaitForExit()
    [pscustomobject]@{ Code = $proc.ExitCode; Out = $out; Err = $err }
}

function Write-ProjectFile {
    param([string]$RelPath, [string]$Content)
    $full = Join-Path $script:Project $RelPath
    $dir = Split-Path -Parent $full
    if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    [System.IO.File]::WriteAllText($full, $Content, (New-Object System.Text.UTF8Encoding($false)))
}

function Read-ProjectFile {
    param([string]$RelPath)
    [System.IO.File]::ReadAllText((Join-Path $script:Project $RelPath))
}

function ConvertFrom-JsonList {
    # Windows PowerShell 5.1 emits a JSON array as ONE object from ConvertFrom-Json;
    # pipe through ForEach-Object so callers get a real flat array.
    param([string]$Text)
    $trimmed = $Text.Trim()
    if (-not $trimmed) { return @() }
    $parsed = $trimmed | ConvertFrom-Json
    if ($null -eq $parsed) { return @() }
    return @($parsed | ForEach-Object { $_ })
}

function Get-Snapshots {
    $res = Invoke-Snap @('list', '--json', '--limit', '100')
    if ($res.Code -ne 0) { throw "list gagal: $($res.Err)" }
    return @(ConvertFrom-JsonList $res.Out)
}

$script:SnapbackBin = (Resolve-Path $SnapbackBin).Path
$script:Root = Join-Path ([System.IO.Path]::GetTempPath()) ("snapback-e2e-" + [Guid]::NewGuid().ToString('N').Substring(0, 10))
$script:DataDir = Join-Path $script:Root 'data'
$script:Project = Join-Path $script:Root 'project'
$script:IpcName = "snapback-e2e-" + $PID + "-" + [Guid]::NewGuid().ToString('N').Substring(0, 8)
$mcproot = Join-Path $script:Root 'mcproot'
$mcpEnv = @{ SNAPBACK_MCP_CONFIG_ROOT = $mcproot; SNAPBACK_MCP_COMMAND = $script:SnapbackBin }

New-Item -ItemType Directory -Force -Path $script:DataDir, $script:Project, (Join-Path $script:Project 'src'), $mcproot | Out-Null

try {
    if (-not (Test-Path $script:SnapbackBin)) { throw "binary tidak ditemukan: $($script:SnapbackBin) (jalankan: cargo build --workspace)" }
    Write-Host "Snapback E2E — data: $($script:DataDir)"
    Write-Host "               project: $($script:Project)"
    Write-Host "               ipc: $($script:IpcName)"

    Write-ProjectFile 'src/app.txt' 'versi satu'
    Write-ProjectFile 'README.md' 'dokumentasi awal'
    Write-ProjectFile '.env' 'SECRET=satu'
    Write-ProjectFile '.gitignore' "ignored.log`n"
    Write-ProjectFile 'ignored.log' 'log-awal'

    Section '1. Folder belum terdaftar'
    $res = Invoke-Snap @('list', '--json')
    Check ($res.Code -eq 0) "list pada folder belum terdaftar tidak error (exit $($res.Code))"
    Check ($res.Out.Trim() -eq '[]') "list --json mengembalikan array kosong"

    Section '2. Watch + checkpoint manual'
    $res = Invoke-Snap @('watch', '--json')
    Check ($res.Code -eq 0) "watch berhasil (exit 0)"
    $projectInfo = $res.Out | ConvertFrom-Json
    $projectId = $projectInfo.id
    Check ($projectInfo.watched -eq $true) "project berstatus watched"
    $res = Invoke-Snap @('watch')
    Check ($res.Code -eq 0 -and $res.Out -match 'Memantau') "watch (teks) menampilkan 'Memantau'"

    $res = Invoke-Snap @('checkpoint', '--reason', 'Awal', '--json')
    Check ($res.Code -eq 0) "checkpoint Awal berhasil"
    $s1 = $res.Out | ConvertFrom-Json
    Check ($s1.label -eq 'Awal') "label snapshot tersimpan ('Awal')"
    Check ($s1.summary -match 'file') "ringkasan bahasa manusia terisi: $($s1.summary)"
    $s1Id = [int]$s1.id

    Write-ProjectFile 'src/app.txt' 'versi dua'
    Write-ProjectFile 'src/new.txt' 'file baru'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Eksperimen', '--json')
    Check ($res.Code -eq 0) "checkpoint Eksperimen berhasil"
    $s2 = $res.Out | ConvertFrom-Json
    $s2Id = [int]$s2.id
    Check ($s2Id -gt $s1Id) "ID snapshot naik ($s1Id -> $s2Id)"
    $changes = @($s2.changes)
    Check ($null -ne ($changes | Where-Object { $_.rel_path -eq 'src/app.txt' -and $_.kind -eq 'modified' })) "perubahan src/app.txt terdeteksi modified"
    Check ($null -ne ($changes | Where-Object { $_.rel_path -eq 'src/new.txt' -and $_.kind -eq 'added' })) "perubahan src/new.txt terdeteksi added"

    Section '3. Watcher otomatis (passive watcher)'
    Write-ProjectFile 'src/watcher.txt' 'otomatis'
    $deadline = (Get-Date).AddSeconds(20)
    $watcherSnap = $null
    while ((Get-Date) -lt $deadline -and -not $watcherSnap) {
        Start-Sleep -Milliseconds 400
        $snaps = Get-Snapshots
        $watcherSnap = $snaps | Where-Object { $_.source -eq 'watcher' -and [int]$_.id -gt $s2Id } | Select-Object -First 1
    }
    Check ($null -ne $watcherSnap) "watcher otomatis membuat snapshot tanpa checkpoint manual"
    if ($watcherSnap) {
        $wChanges = @($watcherSnap.changes)
        Check ($null -ne ($wChanges | Where-Object { $_.rel_path -eq 'src/watcher.txt' })) "snapshot watcher mencatat src/watcher.txt"
        Check ($watcherSnap.summary.Length -gt 0) "snapshot watcher punya ringkasan: $($watcherSnap.summary)"
    }

    Section '4. List + diff'
    $res = Invoke-Snap @('list', '--limit', '50')
    Check ($res.Code -eq 0 -and $res.Out -match 'Eksperimen' -and $res.Out -match '#') "list (teks) menampilkan label & ID"
    $res = Invoke-Snap @('diff', "$s2Id")
    Check ($res.Code -eq 0) "diff snapshot #$s2Id berhasil"
    Check ($res.Out -match '\+\+\+ b/src/app\.txt' -and $res.Out -match '\+versi dua') "diff memuat baris + untuk src/app.txt"
    Check ($res.Out -match '\+file baru') "diff memuat file baru"

    Section '4b. Simpan permanen + label snapshot'
    $res = Invoke-Snap @('pin', "$s2Id", '--json')
    Check ($res.Code -eq 0 -and ($res.Out | ConvertFrom-Json).pinned -eq $true) "pin mengembalikan snapshot dengan pinned=true"
    $res = Invoke-Snap @('list')
    Check ($res.Out -match "#$s2Id\b[^\r\n]*\[disimpan\]") "list (teks) menandai snapshot #$s2Id dengan [disimpan]"
    $res = Invoke-Snap @('label', "$s1Id", 'Arsip sebelum redesign', '--json')
    Check ($res.Code -eq 0 -and ($res.Out | ConvertFrom-Json).label -eq 'Arsip sebelum redesign') "label mengisi label snapshot lama"
    $res = Invoke-Snap @('list')
    Check ($res.Out -match 'Arsip sebelum redesign') "list (teks) menampilkan label snapshot #$s1Id"
    $res = Invoke-Snap @('label', "$s1Id", '--clear', '--json')
    Check ($res.Code -eq 0 -and $null -eq ($res.Out | ConvertFrom-Json).label) "label --clear menghapus label"
    $res = Invoke-Snap @('unpin', "$s2Id", '--json')
    Check ($res.Code -eq 0 -and ($res.Out | ConvertFrom-Json).pinned -eq $false) "unpin melepas simpanan permanen"
    $res = Invoke-Snap @('list')
    Check ($res.Out -notmatch '\[disimpan\]') "list (teks) tidak lagi menandai [disimpan]"

    Section '5. Restore penuh ke snapshot awal (safety backup + trash)'
    $res = Invoke-Snap @('restore', "$s1Id", '--ignore-active')
    Check ($res.Code -eq 0) "restore penuh berhasil (exit 0)"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi satu') "src/app.txt kembali ke 'versi satu'"
    Check ((Read-ProjectFile 'README.md') -eq 'dokumentasi awal') "README.md tidak berubah"
    Check (-not (Test-Path (Join-Path $script:Project 'src/new.txt'))) "src/new.txt dihapus dari proyek"
    Check ((Read-ProjectFile '.env') -eq 'SECRET=satu') ".env (rahasia) tidak pernah dihapus"
    Check ((Read-ProjectFile 'ignored.log') -eq 'log-awal') "ignored.log (.gitignore) tidak pernah dihapus"
    Check ($res.Out -match 'Safety backup: #\d+') "output menyebut safety backup"
    Check ($res.Out -match '\[Snapback\]') "output memuat pesan untuk AI ([Snapback])"
    $trashed = @(Get-ChildItem -Path (Join-Path $script:DataDir 'trash') -Recurse -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -eq 'new.txt' })
    Check ($trashed.Count -ge 1) "file yang dihapus dipindah ke trash internal (bukan hilang)"
    $post = Get-Snapshots
    Check ($null -ne ($post | Where-Object { $_.source -eq 'restore' })) "snapshot post-restore (source=restore) tercatat"
    Check ($null -ne ($post | Where-Object { $_.is_safety_backup -eq $true })) "snapshot cadangan aman (is_safety_backup) tercatat"

    Section '6. Peringatan edit aktif (exit 3)'
    Write-ProjectFile 'README.md' 'edit cepat user'
    Start-Sleep -Milliseconds 600
    $res = Invoke-Snap @('restore', "$s2Id")
    Check ($res.Code -eq 3) "restore saat agent masih menulis mengembalikan exit 3 (dapat $($res.Code))"
    Check ((Read-ProjectFile 'README.md') -eq 'edit cepat user') "disk tidak disentuh saat peringatan aktif"
    $res = Invoke-Snap @('restore', "$s2Id", '--ignore-active')
    Check ($res.Code -eq 0) "restore dengan --ignore-active berhasil"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi dua') "src/app.txt kembali ke 'versi dua'"
    Check ((Read-ProjectFile 'src/new.txt') -eq 'file baru') "src/new.txt kembali ada"
    Check ((Read-ProjectFile 'README.md') -eq 'dokumentasi awal') "README.md ikut pulih ke kondisi snapshot #$s2Id"

    Section '7. Selective restore (--files)'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Titik selective', '--json')
    $s3Id = [int](($res.Out | ConvertFrom-Json).id)
    Write-ProjectFile 'src/app.txt' 'versi tiga'
    Write-ProjectFile 'src/new.txt' 'file baru lagi'
    Write-ProjectFile 'README.md' 'dokumentasi baru'
    $res = Invoke-Snap @('restore', "$s3Id", '--files', 'src/app.txt,src/new.txt', '--ignore-active')
    Check ($res.Code -eq 0) "restore --files berhasil (exit 0)"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi dua') "src/app.txt terpilih ikut dipulihkan"
    Check ((Read-ProjectFile 'src/new.txt') -eq 'file baru') "src/new.txt terpilih ikut dipulihkan"
    Check ((Read-ProjectFile 'README.md') -eq 'dokumentasi baru') "README.md tidak terpilih dibiarkan"

    Section '8. snapback run + undo run + konflik (exit 2) + force'
    $res = Invoke-Snap @('run', '--', 'cmd', '/c', 'echo dibuat-agen>agent.txt')
    Check ($res.Code -eq 0) "snapback run -- cmd berhasil (exit 0)"
    Check ((Read-ProjectFile 'agent.txt').Trim() -eq 'dibuat-agen') "perintah agent dijalankan dan menulis agent.txt"
    $runsRes = Invoke-Snap @('runs', '--json')
    Check ($runsRes.Code -eq 0) "runs --json berhasil (exit 0)"
    $runs = @(ConvertFrom-JsonList $runsRes.Out)
    $run = $runs | Where-Object { $_.actor -eq 'cmd' } | Select-Object -First 1
    Check ($null -ne $run) "run actor 'cmd' tercatat di runs"
    $runId = $run.id
    Check ($run.active -eq $false) "run sudah tidak aktif setelah perintah selesai"
    Check (@($run.touched_files | Where-Object { $_.rel_path -eq 'agent.txt' }).Count -eq 1) "run menyentuh agent.txt"
    $snapsAfterRun = Get-Snapshots
    Check ($null -ne ($snapsAfterRun | Where-Object { $_.source -eq 'cli:wrap' })) "checkpoint pembungkus cli:wrap dibuat"
    Check ($null -ne ($snapsAfterRun | Where-Object { $_.run_id -eq $runId -and $_.source -eq 'run-end' })) "snapshot run-end tertaut ke run"
    $res = Invoke-Snap @('restore', '--run', $runId, '--ignore-active')
    # Nothing changed after the run ended yet: undo should succeed cleanly.
    Check ($res.Code -eq 0) "undo run tanpa perubahan susulan berhasil (exit 0)"
    Check (-not (Test-Path (Join-Path $script:Project 'agent.txt'))) "agent.txt (ditambahkan run) dihapus oleh undo run"

    # Run B edits agent.txt again; the user edits it afterwards -> conflict.
    $res = Invoke-Snap @('run', '--', 'cmd', '/c', 'echo versi-run>agent.txt')
    Check ($res.Code -eq 0) "run kedua berhasil"
    $runs = @(ConvertFrom-JsonList (Invoke-Snap @('runs', '--json')).Out)
    $run2 = $runs | Where-Object { $_.actor -eq 'cmd' } | Select-Object -First 1
    $run2Id = [string]$run2.id
    Write-ProjectFile 'agent.txt' 'diubah-user'
    $res = Invoke-Snap @('restore', '--run', $run2Id, '--ignore-active')
    Check ($res.Code -eq 2) "undo run yang berkonflik mengembalikan exit 2 (dapat $($res.Code))"
    Check ($res.Out -match 'Konflik') "output konflik jelas: $($res.Out.Split("`n")[0])"
    Check ((Read-ProjectFile 'agent.txt') -eq 'diubah-user') "file tidak ditimpa sebelum --force"
    $res = Invoke-Snap @('restore', '--run', $run2Id, '--force', '--ignore-active')
    Check ($res.Code -eq 0) "undo run dengan --force berhasil"
    Check (-not (Test-Path (Join-Path $script:Project 'agent.txt'))) "agent.txt kembali ke kondisi sebelum run kedua (tidak ada)"

    Section '9. Hook subagent + undo sebagian file (--run --files)'
    $res = Invoke-Snap @('hook', '--event', 'subagent-start', '--actor', 'opencode/helper', '--task', 'Tambah catatan')
    Check ($res.Code -eq 0) "hook subagent-start berhasil"
    $subId = $res.Out.Trim()
    Check ($subId.Length -gt 8) "hook mencetak RUN_ID ke stdout: $subId"
    Write-ProjectFile 'docs/notes.md' 'catatan awal'
    Write-ProjectFile 'src/app.txt' 'versi sub'
    $res = Invoke-Snap @('hook', '--event', 'subagent-end', '--run-id', $subId)
    Check ($res.Code -eq 0 -and $res.Out -match 'opencode/helper') "hook subagent-end menutup sesi: $($res.Out.Trim())"
    $runs = @(ConvertFrom-JsonList (Invoke-Snap @('runs', '--json')).Out)
    $subRun = $runs | Where-Object { $_.id -eq $subId } | Select-Object -First 1
    $subTouched = @($subRun.touched_files | ForEach-Object { $_.rel_path })
    Check ($subTouched -contains 'docs/notes.md') "subagent dianggap menyentuh docs/notes.md ($($subTouched -join ', '))"
    Check ($subTouched -contains 'src/app.txt') "subagent dianggap menyentuh src/app.txt"
    $res = Invoke-Snap @('restore', '--run', $subId, '--files', 'docs/notes.md', '--ignore-active')
    Check ($res.Code -eq 0) "undo sebagian file dari run berhasil (exit 0)"
    Check (-not (Test-Path (Join-Path $script:Project 'docs/notes.md'))) "hanya docs/notes.md yang dibatalkan"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi sub') "src/app.txt milik run yang sama dibiarkan"
    $res = Invoke-Snap @('restore', '--run', $subId, '--files', 'src/app.txt', '--ignore-active')
    Check ($res.Code -eq 0) "undo sisa file run (--files src/app.txt) berhasil (exit 0)"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi dua') "src/app.txt kembali ke kondisi sebelum subagent"
    Check (-not (Test-Path (Join-Path $script:Project 'docs/notes.md'))) "docs/notes.md tetap sudah dibatalkan"

    Section '10. Keamanan file sensitif'
    Check ((Read-ProjectFile '.env') -eq 'SECRET=satu') ".env tetap utuh setelah semua restore"
    Check ((Read-ProjectFile 'ignored.log') -eq 'log-awal') "ignored.log tetap utuh setelah semua restore"

    Section '11. GC + status'
    $res = Invoke-Snap @('gc', '--json')
    Check ($res.Code -eq 0) "gc --json berhasil"
    $gc = $res.Out | ConvertFrom-Json
    Check ($null -ne $gc.PSObject.Properties['snapshots_deleted'] -and $null -ne $gc.PSObject.Properties['blobs_deleted'] -and $null -ne $gc.PSObject.Properties['bytes_reclaimed']) "gc mengembalikan statistik lengkap"
    $res = Invoke-Snap @('gc')
    Check ($res.Code -eq 0 -and $res.Out -match 'GC selesai') "gc (teks) menampilkan ringkasan"
    $res = Invoke-Snap @('status', '--json')
    Check ($res.Code -eq 0) "status --json berhasil"
    $status = $res.Out | ConvertFrom-Json
    Check ($status.data_dir -eq $script:DataDir) "status melaporkan data dir yang benar"
    Check ($null -ne (@($status.projects) | Where-Object { $_.id -eq $projectId })) "status mendaftar project kita"

    Section '12. MCP config helper (sandbox SNAPBACK_MCP_CONFIG_ROOT)'
    $claudeCfg = Join-Path $mcproot '.claude.json'
    [System.IO.File]::WriteAllText($claudeCfg, '{"theme":"dark","mcpServers":{"other":{"command":"other-mcp","args":["serve"]}}}', (New-Object System.Text.UTF8Encoding($false)))
    $before = [System.IO.File]::ReadAllText($claudeCfg)
    $res = Invoke-Snap @('mcp-config', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --json (deteksi) berhasil"
    $plans = @(ConvertFrom-JsonList $res.Out)
    $plan = $plans | Where-Object { $_.client -eq 'claude-code' } | Select-Object -First 1
    Check ($null -ne $plan -and $plan.status -eq 'akan_ditambahkan' -and $plan.file_exists -eq $true) "claude-code terdeteksi dan berstatus akan_ditambahkan"
    Check ([System.IO.File]::ReadAllText($claudeCfg) -eq $before) "mode pratinjau tidak mengubah file config"
    $res = Invoke-Snap @('mcp-config', '--client', 'claude-code', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client claude-code --install berhasil"
    $installed = @(ConvertFrom-JsonList $res.Out)
    Check ($installed[0].installed -eq $true) "entri dilaporkan installed"
    $backupPath = $installed[0].backup_path
    Check ($null -ne $backupPath -and (Test-Path $backupPath)) "backup config asli dibuat: $backupPath"
    if ($backupPath -and (Test-Path $backupPath)) {
        Check ([System.IO.File]::ReadAllText($backupPath) -eq $before) "isi backup identik dengan config asli"
    }
    $merged = [System.IO.File]::ReadAllText($claudeCfg) | ConvertFrom-Json
    Check ($merged.theme -eq 'dark') "kunci user 'theme' dipertahankan"
    Check ($merged.mcpServers.other.command -eq 'other-mcp') "MCP server lain ('other') dipertahankan"
    Check ($merged.mcpServers.snapback.command -eq $script:SnapbackBin) "entri snapback memakai path binary yang benar"
    Check ((@($merged.mcpServers.snapback.args) -join ' ') -eq 'mcp') "entri snapback memakai argumen 'mcp'"
    $afterInstall = [System.IO.File]::ReadAllText($claudeCfg)
    $res = Invoke-Snap @('mcp-config', '--client', 'claude-code', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "install ulang idempoten (exit 0)"
    $again = @(ConvertFrom-JsonList $res.Out)
    Check ($again[0].status -eq 'sudah_terpasang' -and $again[0].changed -eq $false) "install ulang tidak mengubah apa pun"
    Check ([System.IO.File]::ReadAllText($claudeCfg) -eq $afterInstall) "file config tidak berubah pada install ulang"
    $res = Invoke-Snap @('mcp-config', '--client', 'codex', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client codex --install berhasil"
    $codexCfg = Get-Content (Join-Path $mcproot '.codex\config.toml') -Raw
    Check ($codexCfg -match '\[mcp_servers\.snapback\]' -and $codexCfg -match 'args = \["mcp"\]') "config TOML Codex berisi blok [mcp_servers.snapback]"
    $res = Invoke-Snap @('mcp-config', '--client', 'tidak-ada', '--json') $mcpEnv
    Check ($res.Code -ne 0 -and ($res.Err + $res.Out) -match 'tidak dikenal') "client tidak dikenal ditolak dengan pesan jelas"

    Write-Host ""
    Write-Host ("SEMUA LULUS: {0} pemeriksaan E2E CLI/daemon." -f $script:Passed) -ForegroundColor Green
    exit 0
}
catch {
    Write-Host ""
    Write-Host ("E2E GAGAL setelah {0} pemeriksaan lulus: {1}" -f $script:Passed, $_.Exception.Message) -ForegroundColor Red
    exit 1
}
finally {
    # Stop the daemon started for this run (unique data dir + IPC endpoint).
    $pidFile = Join-Path $script:DataDir 'run\daemon.pid'
    if (Test-Path $pidFile) {
        $daemonPid = (Get-Content $pidFile -ErrorAction SilentlyContinue | Select-Object -First 1)
        if ($daemonPid -and $daemonPid -match '^\d+$') {
            & taskkill /PID $daemonPid /F 2>$null | Out-Null
        }
    }
    Start-Sleep -Milliseconds 400
    if (-not $KeepTemp -and (Test-Path $script:Root)) {
        try { Remove-Item -Path $script:Root -Recurse -Force -ErrorAction Stop } catch {
            Write-Host ("Catatan: folder temp belum bisa dihapus: {0}" -f $script:Root) -ForegroundColor DarkYellow
        }
    } elseif ($KeepTemp) {
        Write-Host "Folder temp dipertahankan: $($script:Root)"
    }
}
