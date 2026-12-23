import { type ReactNode } from "react";
import type { Snapshot } from "../types";
import {
  formatClock,
  formatDayLabel,
  formatFullTime,
  isSnapshotSaved,
  relativeTime,
  sourceLabel,
} from "../format";
import { ChangeBadges } from "./Changes";
import {
  Badge,
  Button,
  IconChevronDown,
  IconRestore,
  IconShield,
  IconStar,
  Spinner,
  cx,
} from "./ui";

interface SnapshotCardProps {
  snapshot: Snapshot;
  selected: boolean;
  expanded: boolean;
  nowMs: number;
  busy: boolean;
  onSelect: () => void;
  onToggleExpand: () => void;
  onTogglePinned: () => void;
  onRestore: () => void;
  /** Expanded detail panel rendered only for the selected, expanded card. */
  children?: ReactNode;
}

export function SnapshotCard({
  snapshot,
  selected,
  expanded,
  nowMs,
  busy,
  onSelect,
  onToggleExpand,
  onTogglePinned,
  onRestore,
  children,
}: SnapshotCardProps) {
  const label = snapshot.label?.trim();
  const saved = isSnapshotSaved(snapshot);
  return (
    <article
      className={cx(
        "rounded-2xl border transition",
        selected
          ? "border-mint-500/50 bg-ink-850 shadow-[0_12px_44px_-26px_rgba(47,198,132,0.6)]"
          : "border-ink-800 bg-ink-900/60 hover:border-ink-700 hover:bg-ink-900",
      )}
    >
      <div className="flex items-start gap-1.5 px-4 pb-3 pt-3.5">
        <button
          type="button"
          className="block min-w-0 flex-1 cursor-pointer rounded-xl text-left focus-visible:outline focus-visible:outline-2 focus-visible:outline-mint-500/60"
          onClick={onSelect}
          aria-pressed={selected}
          title={formatFullTime(snapshot.created_at)}
        >
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <span className="font-mono text-xl font-semibold leading-none tracking-tight text-ink-100 tabular-nums">
              {formatClock(snapshot.created_at)}
            </span>
            <span className="text-sm text-ink-400">— {relativeTime(snapshot.created_at, nowMs)}</span>
            <span className="ml-auto flex items-center gap-1.5">
              {saved && (
                <Badge tone="amber">
                  <IconStar filled className="h-3 w-3" /> Disimpan
                </Badge>
              )}
              {snapshot.is_safety_backup ? (
                <Badge tone="amber">
                  <IconShield className="h-3 w-3" /> Cadangan aman
                </Badge>
              ) : (
                snapshot.source !== "watcher" && <Badge tone="neutral">{sourceLabel(snapshot.source)}</Badge>
              )}
              <span className="font-mono text-[11px] text-ink-600">#{snapshot.id}</span>
            </span>
          </div>

          <p className="mt-1.5 text-[15px] leading-snug text-ink-100">{snapshot.summary}</p>

          {label && (
            <p className="mt-1 flex items-start gap-1.5 text-xs leading-snug text-ink-300">
              <span className="flex-none text-ink-500">Label:</span>
              <span className="min-w-0 break-words">{label}</span>
            </p>
          )}

          <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
            <ChangeBadges changes={snapshot.changes} />
            <span className="ml-auto text-[11px] text-ink-400">
              {formatDayLabel(snapshot.created_at, nowMs)}
            </span>
          </div>
        </button>

        <button
          type="button"
          onClick={onTogglePinned}
          disabled={busy}
          aria-pressed={snapshot.pinned}
          aria-label={snapshot.pinned ? "Lepas dari simpanan permanen" : "Simpan permanen"}
          title={
            snapshot.pinned
              ? "Disimpan permanen. Klik untuk melepas dari perlindungan pembersihan otomatis."
              : "Simpan permanen — titik ini tidak akan dihapus pembersihan otomatis."
          }
          className={cx(
            "inline-flex h-8 w-8 flex-none items-center justify-center rounded-lg border transition focus-visible:outline focus-visible:outline-2 focus-visible:outline-mint-500/60 disabled:cursor-not-allowed disabled:opacity-45",
            snapshot.pinned
              ? "border-amber-400/50 bg-amber-400/15 text-amber-300 hover:bg-amber-400/25"
              : "border-ink-700 bg-ink-850/60 text-ink-400 hover:border-amber-400/40 hover:text-amber-300",
          )}
        >
          <IconStar filled={snapshot.pinned} />
        </button>
      </div>

      {selected && (
        <div className="flex flex-wrap items-center gap-2 border-t border-ink-800/80 px-4 py-3">
          <Button
            variant="primary"
            onClick={onRestore}
            disabled={busy}
            className="min-w-[11rem] flex-1"
            title="Kembalikan seluruh proyek ke kondisi pada titik ini. Titik aman otomatis dibuat lebih dulu."
          >
            {busy ? (
              <Spinner className="border-ink-950/30 border-t-ink-950" />
            ) : (
              <IconRestore />
            )}
            Balikin ke Titik Ini
          </Button>
          <Button
            variant="secondary"
            onClick={onToggleExpand}
            className="flex-1"
            title="Lihat daftar sesi/subagent, pilih file, dan lihat diff"
          >
            <IconChevronDown className={cx("transition-transform", expanded && "rotate-180")} />
            {expanded ? "Tutup detail" : "Detail & pilih file"}
          </Button>
        </div>
      )}

      {selected && expanded && children && (
        <div className="border-t border-ink-800/80 px-4 py-4">{children}</div>
      )}
    </article>
  );
}
