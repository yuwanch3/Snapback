import type { FileChangeKind } from "./types";

const MONTHS_ID = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "Mei",
  "Jun",
  "Jul",
  "Agu",
  "Sep",
  "Okt",
  "Nov",
  "Des",
];

/** "14:22" in local time. */
export function formatClock(tsMs: number): string {
  const d = new Date(tsMs);
  if (Number.isNaN(d.getTime())) return "--:--";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "21 Des 2026, 14:22" in local time. */
export function formatFullTime(tsMs: number): string {
  const d = new Date(tsMs);
  if (Number.isNaN(d.getTime())) return "-";
  return `${d.getDate()} ${MONTHS_ID[d.getMonth()]} ${d.getFullYear()}, ${formatClock(tsMs)}`;
}

/** Human relative time in Indonesian, e.g. "8 menit lalu". */
export function relativeTime(tsMs: number, nowMs: number = Date.now()): string {
  const diff = Math.max(0, nowMs - tsMs);
  const seconds = Math.floor(diff / 1000);
  if (seconds < 10) return "baru saja";
  if (seconds < 60) return `${seconds} detik lalu`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} menit lalu`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} jam lalu`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "kemarin";
  if (days < 30) return `${days} hari lalu`;
  const months = Math.floor(days / 30);
  if (months < 12) return `${months} bulan lalu`;
  return `${Math.floor(days / 365)} tahun lalu`;
}

/** "Hari ini", "Kemarin", or "21 Des". */
export function formatDayLabel(tsMs: number, nowMs: number = Date.now()): string {
  const d = new Date(tsMs);
  const n = new Date(nowMs);
  if (Number.isNaN(d.getTime())) return "-";
  const dayStart = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diffDays = Math.round((dayStart(n) - dayStart(d)) / 86_400_000);
  if (diffDays === 0) return "Hari ini";
  if (diffDays === 1) return "Kemarin";
  const sameYear = d.getFullYear() === n.getFullYear();
  return `${d.getDate()} ${MONTHS_ID[d.getMonth()]}${sameYear ? "" : ` ${d.getFullYear()}`}`;
}

/** Turn an unknown thrown value (Tauri rejects with strings) into text. */
export function errorText(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error && err.message) return err.message;
  if (err && typeof err === "object" && "message" in err) {
    const message = (err as { message?: unknown }).message;
    if (typeof message === "string" && message.trim()) return message;
  }
  try {
    return JSON.stringify(err);
  } catch {
    return String(err);
  }
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 10 || unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export const KIND_MARKER: Record<FileChangeKind, string> = {
  added: "+",
  modified: "~",
  deleted: "−",
};

export const KIND_LABEL: Record<FileChangeKind, string> = {
  added: "Baru",
  modified: "Diubah",
  deleted: "Dihapus",
};

export function sourceLabel(source: string): string {
  if (source === "watcher") return "Otomatis";
  if (source === "manual") return "Manual";
  if (source === "safety") return "Cadangan aman";
  if (source === "restore") return "Setelah restore";
  if (source === "run-start") return "Awal sesi";
  if (source === "run-end") return "Akhir sesi";
  if (source === "cli:wrap") return "Pembungkus CLI";
  if (source.startsWith("mcp:")) return `MCP · ${source.slice(4)}`;
  if (source.startsWith("cli:")) return `CLI · ${source.slice(4)}`;
  return source;
}

/** Snapshots protected from GC: pinned by the user or carrying a manual label. */
export function isSnapshotSaved(snapshot: {
  pinned: boolean;
  label: string | null;
  is_safety_backup: boolean;
}): boolean {
  if (snapshot.pinned) return true;
  const label = snapshot.label?.trim();
  return Boolean(label) && !snapshot.is_safety_backup;
}

export function shortHash(hash: string | null | undefined): string {
  if (!hash) return "(tidak ada)";
  return hash.length > 12 ? `${hash.slice(0, 12)}…` : hash;
}
