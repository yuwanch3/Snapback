import { type ReactNode } from "react";
import type { Snapshot } from "../types";
import { formatClock, formatDayLabel, formatFullTime, relativeTime, sourceLabel } from "../format";
import { ChangeBadges } from "./Changes";
import {
  Badge,
  Button,
  IconChevronDown,
  IconRestore,
  IconShield,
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
  onRestore,
  children,
}: SnapshotCardProps) {
  return (
    <article
      className={cx(
        "rounded-2xl border transition",
        selected
          ? "border-mint-500/50 bg-ink-850 shadow-[0_12px_44px_-26px_rgba(47,198,132,0.6)]"
          : "border-ink-800 bg-ink-900/60 hover:border-ink-700 hover:bg-ink-900",
      )}
    >
      <button
        type="button"
        className="block w-full cursor-pointer rounded-2xl px-4 pb-3 pt-3.5 text-left focus-visible:outline focus-visible:outline-2 focus-visible:outline-mint-500/60"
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

        <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
          <ChangeBadges changes={snapshot.changes} />
          <span className="ml-auto text-[11px] text-ink-400">
            {formatDayLabel(snapshot.created_at, nowMs)}
          </span>
        </div>
      </button>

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
