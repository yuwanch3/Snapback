import type { T } from "./i18n";
import type {
  BranchEvent,
  BranchEventKind,
  FileChange,
  FileChangeKind,
  RestoreResult,
  Snapshot,
} from "./types";

export interface ChangeCounts {
  added: number;
  modified: number;
  deleted: number;
  total: number;
}

export function countChanges(changes: FileChange[]): ChangeCounts {
  const counts: ChangeCounts = { added: 0, modified: 0, deleted: 0, total: changes.length };
  for (const change of changes) {
    if (change.kind === "added") counts.added += 1;
    else if (change.kind === "modified") counts.modified += 1;
    else counts.deleted += 1;
  }
  return counts;
}

/** "14:22" in local time. */
export function formatClock(tsMs: number): string {
  const d = new Date(tsMs);
  if (Number.isNaN(d.getTime())) return "--:--";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** Human relative time, e.g. "8 menit lalu" / "8 minutes ago". */
export function relativeTime(tsMs: number, nowMs: number, t: T): string {
  const diff = Math.max(0, nowMs - tsMs);
  const seconds = Math.floor(diff / 1000);
  if (seconds < 10) return t.justNow;
  if (seconds < 60) return t.secondsAgo(seconds);
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t.minutesAgo(minutes);
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t.hoursAgo(hours);
  const days = Math.floor(hours / 24);
  if (days === 1) return t.yesterday;
  if (days < 30) return t.daysAgo(days);
  const months = Math.floor(days / 30);
  if (months < 12) return t.monthsAgo(months);
  return t.yearsAgo(Math.floor(days / 365));
}

/** "Hari ini", "Kemarin", or "21 Des" / "21 Dec". */
export function formatDayLabel(tsMs: number, nowMs: number, t: T): string {
  const d = new Date(tsMs);
  const n = new Date(nowMs);
  if (Number.isNaN(d.getTime())) return "-";
  const dayStart = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diffDays = Math.round((dayStart(n) - dayStart(d)) / 86_400_000);
  if (diffDays === 0) return t.today;
  if (diffDays === 1) return t.yesterday;
  const sameYear = d.getFullYear() === n.getFullYear();
  const month = t.months[d.getMonth()] ?? "";
  return `${d.getDate()} ${month}${sameYear ? "" : ` ${d.getFullYear()}`}`;
}

/** Stable local calendar-day key (YYYY-MM-DD) used to group timeline rows. */
export function localDateKey(tsMs: number): string {
  const d = new Date(tsMs);
  if (Number.isNaN(d.getTime())) return "invalid";
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${month}-${day}`;
}

function shortDateLabel(tsMs: number, t: T): string {
  const d = new Date(tsMs);
  if (Number.isNaN(d.getTime())) return "--";
  const month = t.months[d.getMonth()] ?? "";
  return `${d.getDate()} ${month} ${d.getFullYear()}`;
}

/** "25 Des 2026 14:00 – 15:30" (end date repeated when the range crosses midnight). */
export function formatRangeSpan(startMs: number, endMs: number, t: T): string {
  const s = new Date(startMs);
  const e = new Date(endMs);
  if (Number.isNaN(s.getTime()) || Number.isNaN(e.getTime())) return "-";
  const startLabel = `${shortDateLabel(startMs, t)} ${formatClock(startMs)}`;
  const sameDay = localDateKey(startMs) === localDateKey(endMs);
  const endLabel = sameDay
    ? formatClock(endMs)
    : `${shortDateLabel(endMs, t)} ${formatClock(endMs)}`;
  return `${startLabel} – ${endLabel}`;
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

export function kindLabel(kind: FileChangeKind, t: T): string {
  if (kind === "added") return t.kindAdded;
  if (kind === "modified") return t.kindModified;
  return t.kindDeleted;
}

export function kindTextClass(kind: FileChangeKind): string {
  if (kind === "added") return "text-add";
  if (kind === "modified") return "text-mod";
  return "text-del";
}

export function sourceLabel(source: string, t: T): string {
  if (source === "watcher") return t.sourceAuto;
  if (source === "manual") return t.sourceManual;
  if (source === "safety") return t.sourceSafety;
  if (source === "restore") return t.sourceRestore;
  if (source === "run-start") return t.sourceRunStart;
  if (source === "run-end") return t.sourceRunEnd;
  if (source === "cli:wrap") return t.sourceCli;
  if (source.startsWith("mcp:")) return t.sourceMcp;
  if (source.startsWith("cli:")) return t.sourceCli;
  return source;
}

/** Short commit hash shown in branch badges and the branch button. */
export function shortHead(head: string | null | undefined): string {
  const trimmed = head?.trim() ?? "";
  return trimmed ? trimmed.slice(0, 7) : "";
}

export function branchEventKindLabel(kind: BranchEventKind, t: T): string {
  switch (kind) {
    case "created":
      return t.branchEventCreated;
    case "switched":
      return t.branchEventSwitched;
    case "deleted":
      return t.branchEventDeleted;
    case "detached":
      return t.branchEventDetached;
  }
}

/** Localized branch event text composed from the structured event fields. */
export function branchEventSummary(event: BranchEvent, t: T): string {
  switch (event.kind) {
    case "created":
      return t.branchEventCreatedText(event.branch);
    case "deleted":
      return t.branchEventDeletedText(event.branch);
    case "switched":
      return event.previous_branch
        ? t.branchEventSwitchedText(event.previous_branch, event.branch)
        : t.branchEventSwitchedFromDetached(event.branch);
    case "detached":
      return t.branchEventDetachedText(event.branch, event.previous_branch);
  }
}

export function branchSourceLabel(source: string, t: T): string {
  if (source === "snapback") return t.branchSourceSnapback;
  if (source === "git") return t.branchSourceGit;
  if (source === "restore") return t.branchSourceRestore;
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

/** Snapshot title composed from change counts so it follows the UI language. */
export function titleFromChanges(changes: FileChange[], t: T): string {
  const counts = countChanges(changes);
  if (counts.total === 0) return t.titleNoChanges;
  const parts: string[] = [];
  if (counts.added > 0) parts.push(t.titleAdded(counts.added));
  if (counts.modified > 0) parts.push(t.titleModified(counts.modified));
  if (counts.deleted > 0) parts.push(t.titleDeleted(counts.deleted));
  return parts.join(", ");
}

/** A user label wins; otherwise describe the snapshot from its changes. */
export function snapshotTitle(snapshot: Pick<Snapshot, "label" | "changes">, t: T): string {
  const label = snapshot.label?.trim();
  if (label) return label;
  return titleFromChanges(snapshot.changes, t);
}

export function formatActivityAgo(tsMs: number, nowMs: number, t: T): string {
  if (tsMs > 1_000_000_000_000) return relativeTime(tsMs, nowMs, t);
  return t.justNow;
}

/** Localize the few Indonesian notices the backend embeds in diff text. */
export function localizeDiffLine(line: string, t: T): string {
  if (line === "(mode executable berubah)") return t.diffModeChanged;
  if (line === "... (diff dipotong karena terlalu besar)") return t.diffTruncated;
  return line;
}

/** Compose the "message for AI" from the structured restore result. */
export function buildAiMessage(result: RestoreResult, time: string, t: T): string {
  const lines: string[] = [t.aiIntro(time)];
  const sections: Array<[string, string[]]> = [
    [t.aiRestoredHeading, result.restored_files],
    [t.aiDeletedHeading, result.deleted_files],
    [t.aiSkippedHeading, result.skipped_files],
  ];
  let listed = false;
  for (const [heading, files] of sections) {
    if (files.length === 0) continue;
    listed = true;
    lines.push(heading);
    for (const file of files) lines.push(`- ${file}`);
  }
  if (!listed) lines.push(t.aiNoChanges);
  lines.push(t.aiOutro);
  return lines.join("\n");
}
