import { useState } from "react";
import type { ConflictFile, GcResult, RestoreResult } from "../types";
import { copyText } from "../clipboard";
import { formatBytes, shortHash } from "../format";
import {
  Badge,
  Button,
  IconCheck,
  IconClock,
  IconCopy,
  IconFolder,
  IconShield,
  IconTrash,
  IconWarning,
  Modal,
  Spinner,
  Toggle,
  cx,
} from "./ui";

export function ConflictModal({
  conflicts,
  description,
  busy,
  onCancel,
  onForce,
}: {
  conflicts: ConflictFile[];
  description: string;
  busy: boolean;
  onCancel: () => void;
  onForce: () => void;
}) {
  return (
    <Modal
      title="Ada konflik perubahan"
      subtitle={description}
      tone="warn"
      icon={<IconWarning className="h-5 w-5" />}
      onClose={onCancel}
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={busy}>
            Batal
          </Button>
          <Button variant="warn" onClick={onForce} disabled={busy}>
            {busy ? <Spinner className="border-amber-400/30 border-t-amber-400" /> : <IconWarning />}
            Timpa Paksa &amp; Pulihkan
          </Button>
        </>
      }
    >
      <p className="text-sm leading-relaxed text-ink-300">
        File di bawah ini sudah diubah lagi setelah sesi tersebut berakhir, jadi menimpanya
        begitu saja berisiko menghapus perubahan yang lebih baru. Kalau kamu tetap memulihkan,
        perubahan terbaru pada file-file ini akan diganti — tapi kondisinya sekarang tetap
        disimpan sebagai cadangan aman lebih dulu.
      </p>
      <ul className="mt-3 space-y-2">
        {conflicts.map((conflict) => (
          <li
            key={conflict.rel_path}
            className="rounded-xl border border-amber-400/30 bg-amber-400/5 px-3 py-2.5"
          >
            <div className="break-all font-mono text-[12.5px] text-ink-100">
              {conflict.rel_path}
            </div>
            <div className="mt-0.5 text-xs text-ink-400">{conflict.reason}</div>
            <div className="mt-1 flex flex-wrap gap-x-4 gap-y-0.5 text-[11px] text-ink-400">
              <span>
                Di disk sekarang:{" "}
                <code className="font-mono text-ink-200">{shortHash(conflict.current_hash)}</code>
              </span>
              <span>
                Diharapkan sesi:{" "}
                <code className="font-mono text-ink-200">{shortHash(conflict.expected_hash)}</code>
              </span>
            </div>
          </li>
        ))}
      </ul>
      <p className="mt-3 text-xs leading-relaxed text-ink-400">
        Ingin lebih aman? Pilih <strong className="text-ink-200">Batal</strong>, buka “Detail &amp;
        pilih file” pada kartu, lalu centang hanya file yang tidak konflik dan batalkan file itu
        saja.
      </p>
    </Modal>
  );
}

export function ActiveEditModal({
  lastActivityMs,
  description,
  busy,
  onCancel,
  onContinue,
}: {
  lastActivityMs: number;
  description: string;
  busy: boolean;
  onCancel: () => void;
  onContinue: () => void;
}) {
  const ago =
    lastActivityMs > 1_000_000_000_000 ? formatActivityAgo(lastActivityMs) : "kurang dari 3 detik lalu";
  return (
    <Modal
      title="Agent sepertinya masih menulis"
      subtitle={description}
      tone="warn"
      icon={<IconWarning className="h-5 w-5" />}
      onClose={onCancel}
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={busy}>
            Tunggu Dulu
          </Button>
          <Button variant="warn" onClick={onContinue} disabled={busy}>
            {busy ? <Spinner className="border-amber-400/30 border-t-amber-400" /> : <IconClock />}
            Tetap Pulihkan
          </Button>
        </>
      }
    >
      <p className="text-sm leading-relaxed text-ink-300">
        Ada aktivitas tulis file baru-baru ini, kemungkinan dari agent AI yang masih berjalan.
        Kalau dipulihkan sekarang, tulisan agent yang sedang streaming bisa langsung menimpa
        hasil restore.
      </p>
      <div className="mt-3 flex items-center gap-2 rounded-xl border border-amber-400/30 bg-amber-400/5 px-3 py-2.5 text-sm text-amber-400">
        <IconClock className="h-4 w-4 flex-none" />
        Aktivitas tulis terakhir: {ago}.
      </div>
      <p className="mt-3 text-xs leading-relaxed text-ink-400">
        Tunggu beberapa detik sampai agent selesai menulis, lalu coba lagi. Pilih{" "}
        <strong className="text-ink-200">Tetap Pulihkan</strong> hanya kalau kamu yakin agent
        sudah berhenti atau sedang menunggu.
      </p>
    </Modal>
  );
}

function formatActivityAgo(tsMs: number): string {
  const seconds = Math.max(0, Math.round((Date.now() - tsMs) / 1000));
  if (seconds <= 1) return "1 detik lalu";
  if (seconds < 60) return `${seconds} detik lalu`;
  return `${Math.floor(seconds / 60)} menit lalu`;
}

function FileChips({ files, tone }: { files: string[]; tone: "mint" | "danger" | "muted" }) {
  return (
    <div className="mt-1.5 flex flex-wrap gap-1.5">
      {files.map((rel) => (
        <Badge key={rel} tone={tone} className="max-w-full break-all font-mono font-normal">
          {rel}
        </Badge>
      ))}
    </div>
  );
}

export function RestoreResultModal({
  result,
  onClose,
}: {
  result: RestoreResult;
  onClose: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const touched = result.restored_files.length + result.deleted_files.length + result.skipped_files.length;

  const copy = async () => {
    const ok = await copyText(result.message_for_ai);
    if (ok) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2500);
    }
  };

  return (
    <Modal
      title="Berhasil dipulihkan"
      subtitle={`Ringkasan: ${result.summary}`}
      tone="success"
      icon={<IconCheck className="h-5 w-5" />}
      onClose={onClose}
      wide
      footer={
        <>
          <Button variant="primary" onClick={() => void copy()}>
            {copied ? <IconCheck /> : <IconCopy />}
            {copied ? "Tersalin ke clipboard" : "Copy pesan untuk AI"}
          </Button>
          <Button variant="secondary" onClick={onClose}>
            Selesai
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-3 gap-2">
        <Stat label="Dipulihkan" value={result.restored_files.length} tone="mint" />
        <Stat label="Dihapus" value={result.deleted_files.length} tone="danger" />
        <Stat label="Dilewati" value={result.skipped_files.length} tone="muted" />
      </div>

      {touched === 0 && (
        <p className="mt-3 rounded-xl border border-ink-700 bg-ink-900/60 px-3 py-2.5 text-xs text-ink-300">
          Tidak ada file yang perlu diubah — isi disk sudah sesuai dengan titik yang dipilih.
        </p>
      )}

      {result.restored_files.length > 0 && (
        <div className="mt-3">
          <div className="text-xs font-medium text-ink-300">File dipulihkan</div>
          <FileChips files={result.restored_files} tone="mint" />
        </div>
      )}
      {result.deleted_files.length > 0 && (
        <div className="mt-3">
          <div className="text-xs font-medium text-ink-300">
            File dihapus <span className="font-normal text-ink-400">(dipindah ke tempat sampah internal Snapback)</span>
          </div>
          <FileChips files={result.deleted_files} tone="danger" />
        </div>
      )}
      {result.skipped_files.length > 0 && (
        <div className="mt-3">
          <div className="text-xs font-medium text-ink-300">
            File dilewati <span className="font-normal text-ink-400">(tidak aman diubah otomatis)</span>
          </div>
          <FileChips files={result.skipped_files} tone="muted" />
        </div>
      )}

      <div className="mt-3 flex flex-wrap items-center gap-2 text-[11px] text-ink-400">
        {(result.safety_backup_id != null || result.post_restore_snapshot_id != null) && (
          <span className="inline-flex items-center gap-1 text-amber-400">
            <IconShield className="h-3.5 w-3.5" />
          </span>
        )}
        {result.safety_backup_id != null && <span>Cadangan aman sebelum restore: #{result.safety_backup_id}</span>}
        {result.post_restore_snapshot_id != null && (
          <span>Snapshot setelah restore: #{result.post_restore_snapshot_id}</span>
        )}
      </div>

      <div className="mt-4">
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <div className="text-xs font-medium text-ink-300">Pesan untuk AI</div>
          <span className="text-[11px] text-ink-400">
            Tempel ke chat agent supaya konteksnya sinkron dengan file terbaru di disk.
          </span>
        </div>
        <pre className="scrollbar-thin max-h-44 overflow-auto whitespace-pre-wrap break-words rounded-xl border border-ink-700 bg-ink-950/80 p-3 font-mono text-[11.5px] leading-relaxed text-ink-200">
          {result.message_for_ai}
        </pre>
      </div>
    </Modal>
  );
}

function Stat({ label, value, tone }: { label: string; value: number; tone: "mint" | "danger" | "muted" }) {
  const tones: Record<string, string> = {
    mint: "text-mint-400",
    danger: "text-rose-300",
    muted: "text-ink-300",
  };
  return (
    <div className="rounded-xl border border-ink-700/80 bg-ink-900/60 px-3 py-2">
      <div className={cx("font-mono text-2xl font-semibold leading-none tabular-nums", tones[tone])}>
        {value}
      </div>
      <div className="mt-1 text-[11px] text-ink-400">{label}</div>
    </div>
  );
}

export function SettingsModal({
  version,
  dataDir,
  autostart,
  onClose,
  onAutostartChange,
  onOpenDataDir,
  onGc,
}: {
  version: string;
  dataDir: string;
  autostart: boolean;
  onClose: () => void;
  onAutostartChange: (enabled: boolean) => Promise<void>;
  onOpenDataDir: () => void;
  onGc: () => Promise<GcResult>;
}) {
  const [autoBusy, setAutoBusy] = useState(false);
  const [gcBusy, setGcBusy] = useState(false);
  const [gcResult, setGcResult] = useState<GcResult | null>(null);
  const [gcError, setGcError] = useState<string | null>(null);

  const toggleAutostart = async (next: boolean) => {
    setAutoBusy(true);
    try {
      await onAutostartChange(next);
    } finally {
      setAutoBusy(false);
    }
  };

  const runGc = async () => {
    setGcBusy(true);
    setGcError(null);
    setGcResult(null);
    try {
      setGcResult(await onGc());
    } catch (err) {
      setGcError(err instanceof Error ? err.message : String(err));
    } finally {
      setGcBusy(false);
    }
  };

  return (
    <Modal
      title="Pengaturan"
      subtitle="Semua data tersimpan lokal di komputermu."
      icon={<IconFolder className="h-5 w-5" />}
      onClose={onClose}
      footer={
        <Button variant="secondary" onClick={onClose}>
          Tutup
        </Button>
      }
    >
      <div className="space-y-4">
        <section className="flex items-start gap-3 rounded-xl border border-ink-700/80 bg-ink-900/50 p-3.5">
          <div className="min-w-0 flex-1">
            <div className="text-sm font-medium text-ink-100">Jalankan saat komputer menyala</div>
            <p className="mt-0.5 text-xs leading-relaxed text-ink-400">
              Snapback ikut aktif di system tray begitu kamu login, jadi riwayat proyek tetap
              terekam walau jendela ditutup.
            </p>
          </div>
          <Toggle
            checked={autostart}
            onChange={(next) => void toggleAutostart(next)}
            label="Jalankan saat komputer menyala"
            disabled={autoBusy}
          />
        </section>

        <section className="rounded-xl border border-ink-700/80 bg-ink-900/50 p-3.5">
          <div className="text-sm font-medium text-ink-100">Folder data Snapback</div>
          <p className="mt-0.5 text-xs leading-relaxed text-ink-400">
            Berisi database riwayat, blob terkompresi, dan cadangan internal. Jangan pindahkan
            saat daemon berjalan.
          </p>
          <div className="mt-2 break-all rounded-lg border border-ink-700 bg-ink-950/80 px-2.5 py-2 font-mono text-[11.5px] text-ink-300">
            {dataDir || "-"}
          </div>
          <div className="mt-2">
            <Button variant="secondary" onClick={onOpenDataDir} className="!py-1 !text-xs">
              <IconFolder className="h-3.5 w-3.5" />
              Buka folder data
            </Button>
          </div>
        </section>

        <section className="rounded-xl border border-ink-700/80 bg-ink-900/50 p-3.5">
          <div className="text-sm font-medium text-ink-100">Pemeliharaan riwayat</div>
          <p className="mt-0.5 text-xs leading-relaxed text-ink-400">
            Snapback menyimpan riwayat 30 hari terakhir (maksimal sekitar 2 GB per proyek).
            Snapshot dengan label manual selalu dipertahankan. Jalankan pembersihan kapan pun
            untuk menghapus snapshot lama dan blob yatim.
          </p>
          <div className="mt-2">
            <Button variant="secondary" onClick={() => void runGc()} disabled={gcBusy} className="!py-1 !text-xs">
              {gcBusy ? <Spinner className="h-3.5 w-3.5" /> : <IconTrash className="h-3.5 w-3.5" />}
              {gcBusy ? "Membersihkan…" : "Bersihkan riwayat lama (GC)"}
            </Button>
          </div>
          {gcResult && (
            <div className="mt-2 rounded-lg border border-mint-500/30 bg-mint-500/10 px-2.5 py-2 text-xs text-mint-400">
              Selesai: {gcResult.snapshots_deleted} snapshot dihapus, {gcResult.blobs_deleted} blob
              dibersihkan, {formatBytes(gcResult.bytes_reclaimed)} ruang kembali.
            </div>
          )}
          {gcError && (
            <div className="mt-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-2 text-xs text-rose-200">
              Gagal menjalankan GC: {gcError}
            </div>
          )}
        </section>

        <p className="text-center text-[11px] text-ink-400">
          Snapback v{version} · daemon lokal · tanpa cloud, tanpa LLM
        </p>
      </div>
    </Modal>
  );
}
