<#
.SYNOPSIS
  End-to-end verification of the Snapback CLI + daemon (Fase 2) against real
  binaries in an isolated data dir and IPC endpoint.

.DESCRIPTION
  Runs a full scenario: watch, manual + automatic (watcher) snapshots, list,
  diff, pin/unpin/label, full/selective restore, trash, active-edit warning
  (exit 3), undo run + conflict (exit 2) + force, subagent hooks with partial
  undo, GC, status, branch Git + event timeline + branch mismatch restore,
  checkpoint trash/purge, project removal/restore, and the MCP config helper
  for 19 clients (including Antigravity/Hermes/OpenClaw/Goose) in a sandboxed
  config root.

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

function Invoke-Git {
    param([string[]]$GitArgs)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = 'git'
    $psi.Arguments = '-C ' + (ConvertTo-QuotedArg $script:Project) + ' ' + (($GitArgs | ForEach-Object { ConvertTo-QuotedArg ([string]$_) }) -join ' ')
    $psi.WorkingDirectory = $script:Project
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $proc = [System.Diagnostics.Process]::Start($psi)
    $out = $proc.StandardOutput.ReadToEnd()
    $err = $proc.StandardError.ReadToEnd()
    $proc.WaitForExit()
    [pscustomobject]@{ Code = $proc.ExitCode; Out = $out.Trim(); Err = $err.Trim() }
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

    Section '13. Branch Git: kelola branch, event timeline, dan mismatch restore'
    $res = Invoke-Git @('--version')
    Check ($res.Code -eq 0 -and $res.Out -match 'git version') "git CLI tersedia ($($res.Out))"
    $res = Invoke-Git @('init', '-b', 'main')
    Check ($res.Code -eq 0) "git init -b main di folder proyek berhasil"
    Check ((Invoke-Git @('config', 'user.email', 'snapback@example.test')).Code -eq 0) "git config user.email berhasil"
    Check ((Invoke-Git @('config', 'user.name', 'Snapback E2E')).Code -eq 0) "git config user.name berhasil"
    Check ((Invoke-Git @('add', '-A')).Code -eq 0) "git add -A berhasil"
    $res = Invoke-Git @('commit', '-m', 'awal e2e')
    Check ($res.Code -eq 0) "git commit awal berhasil"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'main') "branch aktif awal adalah main"
    # Beri waktu poller daemon mengambil observasi baseline secara senyap.
    Start-Sleep -Milliseconds 2000

    $res = Invoke-Snap @('checkpoint', '--reason', 'Main aman', '--json')
    Check ($res.Code -eq 0) "checkpoint di branch main berhasil"
    $mainSnap = $res.Out | ConvertFrom-Json
    $mainSnapId = [int]$mainSnap.id
    Check ($mainSnap.git_branch -eq 'main') "snapshot mencatat git_branch = main"
    Check ([string]$mainSnap.git_head -match '^[0-9a-f]{7,40}$') "snapshot mencatat git_head commit"

    $res = Invoke-Snap @('branch', 'create', 'fitur/e2e', '--switch')
    Check ($res.Code -eq 0 -and $res.Out -match 'Branch berhasil dibuat dan dipilih' -and $res.Out -match 'fitur/e2e') "branch create --switch berhasil"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'fitur/e2e') "git melaporkan branch aktif fitur/e2e"

    Write-ProjectFile 'src/app.txt' 'fitur draf'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Fitur draf', '--json')
    Check ($res.Code -eq 0) "checkpoint di branch fitur/e2e berhasil"
    $featSnap = $res.Out | ConvertFrom-Json
    $featSnapId = [int]$featSnap.id
    Check ($featSnap.git_branch -eq 'fitur/e2e') "snapshot di branch fitur/e2e mencatat branch-nya"
    Write-ProjectFile 'src/app.txt' 'fitur final'
    Check ((Invoke-Git @('add', '-A')).Code -eq 0) "git add perubahan fitur berhasil"
    $res = Invoke-Git @('commit', '-m', 'fitur selesai')
    Check ($res.Code -eq 0) "git commit di branch fitur/e2e berhasil"

    $res = Invoke-Snap @('branch', 'list')
    Check ($res.Code -eq 0 -and $res.Out -match 'Repo Git :' -and $res.Out -match 'Branch\s*:\s*fitur/e2e' -and $res.Out -match '\*\s+fitur/e2e') "branch list menampilkan branch aktif fitur/e2e"
    $res = Invoke-Snap @('branch', 'list', '--json')
    $branchStatus = $res.Out | ConvertFrom-Json
    Check ($res.Code -eq 0 -and $branchStatus.is_repo -eq $true -and $branchStatus.can_manage -eq $true -and $branchStatus.current_branch -eq 'fitur/e2e') "branch list --json melaporkan status repo yang bisa dikelola"

    $res = Invoke-Snap @('branch', 'events', '--json')
    $branchEvents = @(ConvertFrom-JsonList $res.Out)
    Check (@($branchEvents | Where-Object { $_.kind -eq 'created' -and $_.branch -eq 'fitur/e2e' -and $_.source -eq 'snapback' }).Count -ge 1) "event created untuk fitur/e2e tercatat (source snapback)"
    Check (@($branchEvents | Where-Object { $_.kind -eq 'switched' -and $_.branch -eq 'fitur/e2e' -and $_.previous_branch -eq 'main' }).Count -ge 1) "event switched main -> fitur/e2e tercatat"
    $res = Invoke-Snap @('branch', 'events')
    Check ($res.Code -eq 0 -and $res.Out -match 'fitur/e2e') "branch events (teks) menampilkan event"

    $res = Invoke-Snap @('branch', 'switch', 'main')
    Check ($res.Code -eq 0 -and $res.Out -match 'Berhasil pindah ke branch: main') "branch switch main berhasil"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'main') "git melaporkan branch aktif main"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi dua') "branch switch main mengembalikan file ke commit main"
    $branchEvents = @(ConvertFrom-JsonList (Invoke-Snap @('branch', 'events', '--json')).Out)
    Check (@($branchEvents | Where-Object { $_.kind -eq 'switched' -and $_.branch -eq 'main' -and $_.previous_branch -eq 'fitur/e2e' }).Count -ge 1) "event switched kembali ke main tercatat"

    # Aksi branch langsung lewat git (di luar Snapback, seperti dilakukan agent).
    $res = Invoke-Git @('switch', 'fitur/e2e')
    Check ($res.Code -eq 0) "git switch eksternal ke fitur/e2e berhasil"
    $externalSeen = $false
    for ($i = 0; $i -lt 15; $i++) {
        Start-Sleep -Milliseconds 400
        $er = Invoke-Snap @('branch', 'events', '--json')
        if ($er.Code -eq 0) {
            $evs = @(ConvertFrom-JsonList $er.Out)
            if (@($evs | Where-Object { $_.source -eq 'git' -and $_.kind -eq 'switched' -and $_.branch -eq 'fitur/e2e' -and $_.previous_branch -eq 'main' }).Count -ge 1) { $externalSeen = $true; break }
        }
    }
    Check $externalSeen "event switched dari git eksternal terdeteksi daemon (source 'git')"
    $res = Invoke-Git @('switch', 'main')
    Check ($res.Code -eq 0) "git switch eksternal kembali ke main berhasil"
    Start-Sleep -Milliseconds 1400

    # Restore snapshot fitur saat berada di main: tidak boleh pindah branch diam-diam.
    Check ([string]::IsNullOrWhiteSpace((Invoke-Git @('status', '--porcelain')).Out)) "worktree bersih sebelum uji mismatch"
    $res = Invoke-Snap @('restore', "$featSnapId", '--ignore-active')
    Check ($res.Code -eq 4) "restore snapshot branch lain tanpa opsi keluar dengan kode 4"
    Check (($res.Out + $res.Err) -match 'Peringatan branch:' -and ($res.Out + $res.Err) -match '--ignore-branch' -and ($res.Out + $res.Err) -match '--switch-branch') "pesan mismatch menawarkan --ignore-branch dan --switch-branch"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'main') "restore mismatch tidak memindah branch"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'versi dua') "restore mismatch tidak mengubah file"

    $res = Invoke-Snap @('restore', "$featSnapId", '--ignore-branch', '--ignore-active')
    Check ($res.Code -eq 0) "restore --ignore-branch berhasil (exit 0)"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'fitur draf') "file dipulihkan dari snapshot fitur"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'main') "branch tetap main setelah --ignore-branch"
    $res = Invoke-Git @('checkout', '--', '.')
    Check ($res.Code -eq 0 -and (Read-ProjectFile 'src/app.txt') -eq 'versi dua') "git checkout -- . mengembalikan worktree main"

    $res = Invoke-Snap @('restore', "$featSnapId", '--switch-branch', '--ignore-active', '--json')
    Check ($res.Code -eq 0) "restore --switch-branch berhasil (exit 0)"
    $switchResult = $res.Out | ConvertFrom-Json
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'fitur/e2e') "restore --switch-branch memindah ke branch snapshot"
    Check ((Read-ProjectFile 'src/app.txt') -eq 'fitur draf') "file dipulihkan setelah pindah branch"
    Check ($null -ne $switchResult.safety_backup_id) "safety snapshot pra-pindah branch dibuat"
    $branchEvents = @(ConvertFrom-JsonList (Invoke-Snap @('branch', 'events', '--json')).Out)
    Check (@($branchEvents | Where-Object { $_.source -eq 'restore' -and $_.kind -eq 'switched' -and $_.branch -eq 'fitur/e2e' }).Count -ge 1) "event switched source 'restore' tercatat"

    $res = Invoke-Git @('checkout', '--', '.')
    Check ($res.Code -eq 0 -and (Read-ProjectFile 'src/app.txt') -eq 'fitur final') "worktree fitur dikembalikan ke commit fitur"
    $res = Invoke-Snap @('branch', 'switch', 'main')
    Check ($res.Code -eq 0) "kembali ke branch main berhasil"
    $res = Invoke-Git @('merge', 'fitur/e2e')
    Check ($res.Code -eq 0) "merge fitur/e2e ke main berhasil"
    $res = Invoke-Snap @('branch', 'delete', 'fitur/e2e')
    Check ($res.Code -eq 0 -and $res.Out -match "Branch 'fitur/e2e' dihapus") "branch delete aman (sudah di-merge) berhasil"
    $branchStatus = (Invoke-Snap @('branch', 'list', '--json')).Out | ConvertFrom-Json
    Check (@($branchStatus.branches | Where-Object { $_.name -eq 'fitur/e2e' }).Count -eq 0 -and $branchStatus.current_branch -eq 'main') "fitur/e2e hilang dari daftar branch dan aktif di main"

    Section '14. Hapus checkpoint ke sampah, pulihkan, dan hapus permanen'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Calon sampah', '--json')
    Check ($res.Code -eq 0) "checkpoint untuk uji sampah berhasil"
    $trashId = [int](($res.Out | ConvertFrom-Json).id)
    $res = Invoke-Snap @('delete', "$trashId")
    Check ($res.Code -eq 0 -and $res.Out -match 'dipindahkan ke sampah') "delete memindahkan snapshot ke sampah"
    $activeIds = @(ConvertFrom-JsonList (Invoke-Snap @('list', '--json', '--limit', '200')).Out | ForEach-Object { [int]$_.id })
    Check ($activeIds -notcontains $trashId) "snapshot tidak muncul di list aktif"
    $trashEntries = @(ConvertFrom-JsonList (Invoke-Snap @('trash', 'list', '--json')).Out)
    $trashEntry = $trashEntries | Where-Object { [int]$_.id -eq $trashId } | Select-Object -First 1
    Check ($null -ne $trashEntry -and $null -ne $trashEntry.deleted_at) "snapshot muncul di trash list dengan deleted_at"
    $res = Invoke-Snap @('trash', 'list')
    Check ($res.Code -eq 0 -and $res.Out -match "#$trashId\s+.*dihapus") "trash list (teks) menampilkan snapshot terhapus"
    $res = Invoke-Snap @('trash', 'restore', "$trashId")
    Check ($res.Code -eq 0 -and $res.Out -match "Snapshot #$trashId dipulihkan dari sampah") "trash restore mengembalikan snapshot"
    $activeIds = @(ConvertFrom-JsonList (Invoke-Snap @('list', '--json', '--limit', '200')).Out | ForEach-Object { [int]$_.id })
    Check ($activeIds -contains $trashId) "snapshot kembali muncul di list aktif"
    $res = Invoke-Snap @('delete', "$trashId")
    Check ($res.Code -eq 0) "delete ulang ke sampah berhasil"
    $res = Invoke-Snap @('trash', 'purge', "$trashId")
    Check ($res.Code -ne 0 -and (($res.Out + $res.Err) -match 'tidak bisa dibatalkan') -and (($res.Out + $res.Err) -match '--yes')) "trash purge tanpa --yes ditolak"
    $trashIds = @(ConvertFrom-JsonList (Invoke-Snap @('trash', 'list', '--json')).Out | ForEach-Object { [int]$_.id })
    Check ($trashIds -contains $trashId) "snapshot masih di sampah setelah purge ditolak"
    $res = Invoke-Snap @('trash', 'purge', "$trashId", '--yes')
    Check ($res.Code -eq 0 -and $res.Out -match "Snapshot #$trashId dihapus permanen" -and $res.Out -match 'blob dibersihkan' -and $res.Out -match 'byte dibebaskan') "trash purge --yes menghapus permanen beserta blob"
    $trashIds = @(ConvertFrom-JsonList (Invoke-Snap @('trash', 'list', '--json')).Out | ForEach-Object { [int]$_.id })
    Check ($trashIds -notcontains $trashId) "snapshot hilang dari sampah setelah purge"

    $res = Invoke-Snap @('checkpoint', '--reason', 'Hapus langsung', '--json')
    Check ($res.Code -eq 0) "checkpoint untuk hapus permanen langsung berhasil"
    $directId = [int](($res.Out | ConvertFrom-Json).id)
    $res = Invoke-Snap @('delete', "$directId", '--permanent')
    Check ($res.Code -ne 0 -and (($res.Out + $res.Err) -match '--yes')) "delete --permanent tanpa --yes ditolak"
    $res = Invoke-Snap @('delete', "$directId", '--permanent', '--yes')
    Check ($res.Code -eq 0 -and $res.Out -match "Snapshot #$directId dihapus permanen") "delete --permanent --yes menghapus langsung"
    $activeIds = @(ConvertFrom-JsonList (Invoke-Snap @('list', '--json', '--limit', '200')).Out | ForEach-Object { [int]$_.id })
    Check ($activeIds -notcontains $directId) "snapshot terhapus permanen tidak ada di list"

    Section '15. Hapus proyek dari Snapback (file proyek tetap aman)'
    $markerPath = Join-Path $script:Project 'marker-jangan-dihapus.txt'
    [System.IO.File]::WriteAllText($markerPath, 'file proyek asli', (New-Object System.Text.UTF8Encoding($false)))
    $projects = @(ConvertFrom-JsonList (Invoke-Snap @('project', 'list', '--json')).Out)
    $activeProj = $projects | Where-Object { $_.id -eq $projectId } | Select-Object -First 1
    Check ($null -ne $activeProj -and $null -eq $activeProj.deleted_at) "project list aktif memuat proyek"
    $res = Invoke-Snap @('project', 'remove')
    Check ($res.Code -eq 0 -and $res.Out -match 'dipindahkan ke sampah Snapback' -and $res.Out -match 'TIDAK dihapus') "project remove (soft) berhasil dan menjelaskan file aman"
    Check ((Test-Path $markerPath) -and (Read-ProjectFile 'marker-jangan-dihapus.txt') -eq 'file proyek asli') "file proyek tetap ada setelah soft remove"
    $projects = @(ConvertFrom-JsonList (Invoke-Snap @('project', 'list', '--json')).Out)
    Check (@($projects | Where-Object { $_.id -eq $projectId }).Count -eq 0) "proyek tidak muncul di daftar aktif"
    $trashProjects = @(ConvertFrom-JsonList (Invoke-Snap @('project', 'list', '--include-trash', '--json')).Out)
    $trashProj = $trashProjects | Where-Object { $_.id -eq $projectId } | Select-Object -First 1
    Check ($null -ne $trashProj -and $null -ne $trashProj.deleted_at) "proyek muncul di project list --include-trash"
    $res = Invoke-Snap @('project', 'list', '--include-trash')
    Check ($res.Code -eq 0 -and $res.Out -match '\[sampah\]') "project list --include-trash (teks) menandai [sampah]"
    $res = Invoke-Snap @('project', 'restore')
    Check ($res.Code -eq 0 -and $res.Out -match "Proyek '.*' dipulihkan ke Snapback") "project restore memulihkan proyek"
    $projects = @(ConvertFrom-JsonList (Invoke-Snap @('project', 'list', '--json')).Out)
    Check (@($projects | Where-Object { $_.id -eq $projectId }).Count -eq 1) "proyek aktif kembali setelah restore"
    $res = Invoke-Snap @('project', 'remove', '--permanent')
    Check ($res.Code -ne 0 -and (($res.Out + $res.Err) -match '--yes')) "project remove --permanent tanpa --yes ditolak"
    $res = Invoke-Snap @('project', 'remove', '--permanent', '--yes')
    Check ($res.Code -eq 0 -and $res.Out -match 'dihapus permanen dari Snapback' -and $res.Out -match 'TIDAK dihapus') "project remove --permanent --yes berhasil dan menjelaskan file aman"
    $projects = @(ConvertFrom-JsonList (Invoke-Snap @('project', 'list', '--include-trash', '--json')).Out)
    Check (@($projects | Where-Object { $_.id -eq $projectId }).Count -eq 0) "proyek hilang total dari Snapback (termasuk sampah)"
    Check ((Test-Path $markerPath) -and (Read-ProjectFile 'marker-jangan-dihapus.txt') -eq 'file proyek asli') "file proyek tetap aman setelah hapus permanen"
    $res = Invoke-Snap @('project', 'restore')
    Check ($res.Code -ne 0) "project restore setelah hapus permanen gagal wajar"

    Section '16. MCP config: Antigravity, Hermes, OpenClaw, Goose'
    $agyCfg = Join-Path $mcproot '.gemini\config\mcp_config.json'
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $agyCfg) | Out-Null
    [System.IO.File]::WriteAllText($agyCfg, '{"theme":"dark","mcpServers":{"other":{"command":"other-mcp","args":["serve"]}}}', (New-Object System.Text.UTF8Encoding($false)))
    $res = Invoke-Snap @('mcp-config', '--client', 'antigravity', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client antigravity (pratinjau) berhasil"
    $agyPlan = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($agyPlan.client -eq 'antigravity' -and $agyPlan.file_exists -eq $true -and $agyPlan.status -eq 'akan_ditambahkan' -and $agyPlan.changed -eq $true -and $agyPlan.installed -eq $false) "Antigravity terdeteksi di ~/.gemini/config/mcp_config.json dan siap ditambahkan"
    Check ($agyPlan.snippet.mcpServers.snapback.command -eq $script:SnapbackBin -and (@($agyPlan.snippet.mcpServers.snapback.args) -join ' ') -eq 'mcp') "snippet Antigravity memakai container mcpServers"
    Check ([System.IO.File]::ReadAllText($agyCfg) -notmatch 'snapback') "mode pratinjau Antigravity tidak mengubah file"
    $res = Invoke-Snap @('mcp-config', '--client', 'antigravity-cli', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client antigravity-cli --install berhasil (alias)"
    $agyInstalled = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($agyInstalled.client -eq 'antigravity' -and $agyInstalled.installed -eq $true) "alias antigravity-cli memetakan ke client antigravity"
    $agyJson = [System.IO.File]::ReadAllText($agyCfg) | ConvertFrom-Json
    Check ($agyJson.theme -eq 'dark' -and $agyJson.mcpServers.other.command -eq 'other-mcp') "config Antigravity lain dipertahankan"
    Check ($agyJson.mcpServers.snapback.command -eq $script:SnapbackBin -and (@($agyJson.mcpServers.snapback.args) -join ' ') -eq 'mcp') "entri mcpServers.snapback Antigravity benar"
    Check ($null -ne $agyInstalled.backup_path -and (Test-Path $agyInstalled.backup_path)) "backup config Antigravity dibuat"
    $res = Invoke-Snap @('mcp-config', '--client', 'agy', '--json') $mcpEnv
    $agyAgain = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($agyAgain.client -eq 'antigravity' -and $agyAgain.status -eq 'sudah_terpasang' -and $agyAgain.changed -eq $false) "alias agy melaporkan sudah_terpasang dan idempoten"

    $hermesCfg = Join-Path $mcproot '.hermes\config.yaml'
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $hermesCfg) | Out-Null
    [System.IO.File]::WriteAllText($hermesCfg, "model: `"gpt-4`"`nmcp_servers:`n  other:`n    command: `"other-mcp`"`n", (New-Object System.Text.UTF8Encoding($false)))
    $res = Invoke-Snap @('mcp-config', '--client', 'hermes', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client hermes --install berhasil"
    $hermesPlan = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($hermesPlan.client -eq 'hermes' -and $hermesPlan.installed -eq $true -and $hermesPlan.changed -eq $true) "Hermes melaporkan config ditulis"
    $hermesText = [System.IO.File]::ReadAllText($hermesCfg)
    Check ($hermesText -match 'model:\s*"gpt-4"' -and $hermesText -match 'other:' -and $hermesText -match '(?m)^mcp_servers:$' -and $hermesText -match '(?m)^  snapback:$') "YAML Hermes mempertahankan key lama dan menambah entri di mcp_servers"
    Check ($hermesText -match '(?m)^    args: \["mcp"\]$' -and $hermesText -match '(?m)^    command: "') "blok snapback Hermes berisi command dan args mcp"
    Check (([regex]::Matches($hermesText, 'snapback:')).Count -eq 1) "entri snapback Hermes tidak digandakan"
    $res = Invoke-Snap @('mcp-config', '--client', 'hermes', '--install', '--json') $mcpEnv
    $hermesAgain = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($hermesAgain.status -eq 'sudah_terpasang' -and $hermesAgain.changed -eq $false) "install ulang Hermes idempoten"

    $clawCfg = Join-Path $mcproot '.openclaw\openclaw.json'
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $clawCfg) | Out-Null
    [System.IO.File]::WriteAllText($clawCfg, "{`n  // komentar konfigurasi OpenClaw`n  `"gateway`": { `"port`": 18789, },`n}`n", (New-Object System.Text.UTF8Encoding($false)))
    $res = Invoke-Snap @('mcp-config', '--client', 'openclaw', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client openclaw --install berhasil (JSON5)"
    $clawPlan = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($clawPlan.client -eq 'openclaw' -and $clawPlan.installed -eq $true -and $clawPlan.changed -eq $true) "OpenClaw melaporkan config JSON5 ditulis"
    $clawText = [System.IO.File]::ReadAllText($clawCfg)
    $clawJson = $clawText | ConvertFrom-Json
    Check ($clawJson.gateway.port -eq 18789) "key gateway OpenClaw dipertahankan"
    Check ($clawJson.mcp.servers.snapback.enabled -eq $true -and (@($clawJson.mcp.servers.snapback.args) -join ' ') -eq 'mcp' -and $clawJson.mcp.servers.snapback.command -eq $script:SnapbackBin) "entri mcp.servers.snapback OpenClaw benar"
    $res = Invoke-Snap @('mcp-config', '--client', 'openclaw', '--json') $mcpEnv
    $clawAgain = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($clawAgain.status -eq 'sudah_terpasang' -and $clawAgain.changed -eq $false) "install ulang OpenClaw idempoten"

    $gooseCfg = Join-Path $mcproot 'Block\goose\config\config.yaml'
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $gooseCfg) | Out-Null
    [System.IO.File]::WriteAllText($gooseCfg, "GOOSE_PROVIDER: `"openai`"`n", (New-Object System.Text.UTF8Encoding($false)))
    $res = Invoke-Snap @('mcp-config', '--client', 'goose', '--install', '--json') $mcpEnv
    Check ($res.Code -eq 0) "mcp-config --client goose --install berhasil"
    $goosePlan = @(ConvertFrom-JsonList $res.Out)[0]
    Check ($goosePlan.client -eq 'goose' -and $goosePlan.installed -eq $true -and $goosePlan.config_path -eq $gooseCfg) "Goose menulis ke path config platform yang benar"
    $gooseText = [System.IO.File]::ReadAllText($gooseCfg)
    Check ($gooseText -match 'GOOSE_PROVIDER' -and $gooseText -match '(?m)^extensions:$' -and $gooseText -match '(?m)^  snapback:$' -and $gooseText -match '(?m)^    type: stdio$' -and $gooseText -match '(?m)^    args: \["mcp"\]$') "YAML Goose berisi extensions.snapback dengan cmd dan args"

    $detected = @(ConvertFrom-JsonList (Invoke-Snap @('mcp-config', '--json') $mcpEnv).Out | ForEach-Object { $_.client })
    $missing = @(@('claude-code', 'codex', 'antigravity', 'hermes', 'openclaw', 'goose') | Where-Object { $detected -notcontains $_ })
    Check ($missing.Count -eq 0) "mcp-config mendeteksi semua client yang config-nya ada (termasuk Antigravity/Hermes/OpenClaw/Goose)"

    Section '17. Pantau folder tersembunyi + segarkan pemantauan'

    # Section 15 removed the project permanently from Snapback; watch re-registers it.
    $res = Invoke-Snap @('watch', '--json')
    Check ($res.Code -eq 0) "watch mendaftarkan ulang proyek setelah hapus permanen"
    $hiddenProject = $res.Out | ConvertFrom-Json
    Check ($hiddenProject.watched -eq $true -and $hiddenProject.watch_hidden -eq $false) "watch default: memantau aktif, folder tersembunyi mati"

    Write-ProjectFile '.github/workflows/e2e.yml' 'name: e2e'
    Write-ProjectFile '.vscode/settings.json' '{}'
    Write-ProjectFile '.snapback/internal.txt' 'internal'
    Write-ProjectFile 'src/hidden-regular.txt' 'awal'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Default hidden off', '--json')
    Check ($res.Code -eq 0) "checkpoint default hidden-off berhasil"
    $defaultHiddenSnap = $res.Out | ConvertFrom-Json
    $defaultHiddenId = [int]$defaultHiddenSnap.id
    $defaultHiddenFiles = @($defaultHiddenSnap.files | ForEach-Object { $_.rel_path })
    Check ($defaultHiddenFiles -contains 'src/hidden-regular.txt' -and $defaultHiddenFiles -notcontains '.github/workflows/e2e.yml' -and $defaultHiddenFiles -notcontains '.env' -and $defaultHiddenFiles -notcontains '.git/HEAD') "checkpoint default tidak menyertakan file/folder tersembunyi maupun .git"

    $res = Invoke-Snap @('watch', '--hidden', '--json')
    Check ($res.Code -eq 0) "watch --hidden berhasil (exit 0)"
    $hiddenInfo = $res.Out | ConvertFrom-Json
    Check ($hiddenInfo.watched -eq $true -and $hiddenInfo.watch_hidden -eq $true) "watch --hidden menyalakan preferensi hidden proyek"
    $persistedHidden = (Invoke-Snap @('watch', '--json')).Out | ConvertFrom-Json
    Check ($persistedHidden.watch_hidden -eq $true) "preferensi hidden tersimpan dan dipakai watch berikutnya"

    # Watcher with hidden enabled must auto-capture edits in dot-folders.
    Write-ProjectFile '.github/workflows/e2e.yml' 'name: e2e-hidden-watch'
    $hiddenWatcherSnap = $null
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline -and -not $hiddenWatcherSnap) {
        Start-Sleep -Milliseconds 400
        $snaps = Get-Snapshots
        $hiddenWatcherSnap = $snaps | Where-Object {
            $_.source -eq 'watcher' -and [int]$_.id -gt $defaultHiddenId -and
            (@($_.files | ForEach-Object { $_.rel_path }) -contains '.github/workflows/e2e.yml')
        } | Select-Object -First 1
    }
    Check ($null -ne $hiddenWatcherSnap) "watcher hidden otomatis menangkap perubahan .github tanpa checkpoint manual"
    if ($hiddenWatcherSnap) {
        $hiddenWatcherFiles = @($hiddenWatcherSnap.files | ForEach-Object { $_.rel_path })
        Check ($hiddenWatcherFiles -contains '.github/workflows/e2e.yml' -and $hiddenWatcherFiles -contains '.git/HEAD' -and $hiddenWatcherFiles -contains '.env' -and $hiddenWatcherFiles -notcontains '.snapback/internal.txt') "snapshot hidden memuat .git/.github/.env tetapi tetap mengecualikan folder internal .snapback"
    }

    # Tracked .git internals are observed but never overwritten/deleted on restore.
    Write-ProjectFile '.git/snapback-e2e-probe.txt' 'probe-asli'
    Write-ProjectFile 'src/hidden-regular.txt' 'sebelum-probe'
    $res = Invoke-Snap @('checkpoint', '--reason', 'Hidden Git probe', '--json')
    Check ($res.Code -eq 0) "checkpoint dengan file probe di .git berhasil"
    $probeSnap = $res.Out | ConvertFrom-Json
    $probeSnapId = [int]$probeSnap.id
    $probeFiles = @($probeSnap.files | ForEach-Object { $_.rel_path })
    Check ($probeFiles -contains '.git/snapback-e2e-probe.txt') "checkpoint hidden merekam file di dalam .git"

    Write-ProjectFile '.git/snapback-e2e-probe.txt' 'probe-diubah'
    Write-ProjectFile 'src/hidden-regular.txt' 'sesudah-probe'
    $res = Invoke-Snap @('restore', "$probeSnapId", '--ignore-active', '--json')
    Check ($res.Code -eq 0) "restore snapshot hidden berhasil (exit 0)"
    $hiddenRestore = $res.Out | ConvertFrom-Json
    Check ((Read-ProjectFile '.git/snapback-e2e-probe.txt') -eq 'probe-diubah') "restore TIDAK menimpa file di dalam .git"
    Check ((Read-ProjectFile 'src/hidden-regular.txt') -eq 'sebelum-probe') "restore tetap memulihkan file biasa"
    Check (@($hiddenRestore.skipped_files) -contains '.git/snapback-e2e-probe.txt') "restore melaporkan .git/snapback-e2e-probe.txt di skipped_files"

    $res = Invoke-Snap @('watch', '--no-hidden', '--json')
    Check ($res.Code -eq 0 -and (($res.Out | ConvertFrom-Json).watch_hidden -eq $false)) "watch --no-hidden mematikan pemantauan folder tersembunyi"
    $res = Invoke-Snap @('checkpoint', '--reason', 'Hidden off lagi', '--json')
    Check ($res.Code -eq 0) "checkpoint setelah hidden dimatikan berhasil"
    $offSnap = $res.Out | ConvertFrom-Json
    $offFiles = @($offSnap.files | ForEach-Object { $_.rel_path })
    Check ($offFiles -contains 'src/hidden-regular.txt' -and $offFiles -notcontains '.github/workflows/e2e.yml' -and $offFiles -notcontains '.git/HEAD' -and $offFiles -notcontains '.vscode/settings.json') "checkpoint kembali mengecualikan file/folder tersembunyi"

    # Refresh watching: stop the watcher, make edits + branch actions while
    # unwatched, then refresh must re-attach, capture missed changes, and record
    # branch events that happened in between.
    $res = Invoke-Snap @('unwatch')
    Check ($res.Code -eq 0 -and $res.Out -match 'berhenti memantau') "unwatch menghentikan watcher sebelum uji refresh"
    Write-ProjectFile 'src/missed-while-unwatched.txt' 'terlewat'
    Check ((Invoke-Git @('switch', '-c', 'fitur-refresh')).Code -eq 0) "git switch -c fitur-refresh saat tidak dipantau berhasil"
    Check ((Invoke-Git @('rev-parse', '--abbrev-ref', 'HEAD')).Out -eq 'fitur-refresh') "branch aktif fitur-refresh sebelum refresh"

    $res = Invoke-Snap @('watch', '--refresh', '--json')
    Check ($res.Code -eq 0) "watch --refresh berhasil (exit 0)"
    $refreshInfo = $res.Out | ConvertFrom-Json
    Check ($refreshInfo.watched -eq $true -and $refreshInfo.watch_hidden -eq $false) "watch --refresh memasang ulang watcher dan mempertahankan preferensi hidden"

    $latestRes = Invoke-Snap @('list', '--json', '--limit', '1')
    Check ($latestRes.Code -eq 0) "list setelah refresh berhasil"
    $refreshSnap = @(ConvertFrom-JsonList $latestRes.Out)[0]
    $refreshSnapId = [int]$refreshSnap.id
    $refreshFiles = @($refreshSnap.files | ForEach-Object { $_.rel_path })
    $refreshChanges = @($refreshSnap.changes)
    Check ($refreshFiles -contains 'src/missed-while-unwatched.txt') "refresh merekam file yang berubah saat watcher tidak aktif"
    Check ($null -ne ($refreshChanges | Where-Object { $_.rel_path -eq 'src/missed-while-unwatched.txt' -and $_.kind -eq 'added' }) -and $refreshSnap.source -eq 'watcher') "snapshot refresh mendeteksi file terlewat sebagai added dari watcher"

    $branchEvents = @(ConvertFrom-JsonList (Invoke-Snap @('branch', 'events', '--json')).Out)
    Check (@($branchEvents | Where-Object { $_.source -eq 'git' -and $_.kind -eq 'created' -and $_.branch -eq 'fitur-refresh' }).Count -ge 1) "refresh mendeteksi branch baru yang dibuat saat tidak dipantau"
    Check (@($branchEvents | Where-Object { $_.source -eq 'git' -and $_.kind -eq 'switched' -and $_.branch -eq 'fitur-refresh' -and $_.previous_branch -eq 'main' }).Count -ge 1) "refresh mendeteksi perpindahan branch main -> fitur-refresh"

    $res = Invoke-Snap @('watch', '--refresh')
    Check ($res.Code -eq 0 -and $res.Out -match 'disegarkan') "watch --refresh (teks) menampilkan konfirmasi penyegaran"

    # The re-attached watcher must keep capturing new edits without manual checkpoints.
    Write-ProjectFile 'src/post-refresh.txt' 'setelah-refresh'
    $postRefreshSnap = $null
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline -and -not $postRefreshSnap) {
        Start-Sleep -Milliseconds 400
        $snaps = Get-Snapshots
        $postRefreshSnap = $snaps | Where-Object {
            $_.source -eq 'watcher' -and [int]$_.id -gt $refreshSnapId -and
            (@($_.files | ForEach-Object { $_.rel_path }) -contains 'src/post-refresh.txt')
        } | Select-Object -First 1
    }
    Check ($null -ne $postRefreshSnap) "watcher hasil refresh tetap menangkap perubahan baru secara otomatis"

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
