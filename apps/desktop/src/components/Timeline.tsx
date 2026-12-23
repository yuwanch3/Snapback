import React from "react";
import type { Snapshot } from "../types";
import { formatClock, formatDayLabel, isSnapshotSaved, relativeTime, sourceLabel } from "../format";
import { IconChevronLeft, IconChevronRight, cx } from "./ui";

interface TimelineProps {
  /** Chronological order: oldest first, newest last. */
  snapshots: Snapshot[];
  selectedId: number | null;
  onSelect: (id: number) => void;
  nowMs: number;
}

function markerTone(snapshot: Snapshot): string {
  if (snapshot.pinned) return "bg-amber-300";
  if (snapshot.is_safety_backup) return "bg-amber-400";
  if (snapshot.source.startsWith("mcp:") || snapshot.source.startsWith("cli:")) return "bg-sky-400";
  if (snapshot.source === "watcher") return "bg-ink-400";
  return "bg-mint-400";
}

export function Timeline({ snapshots, selectedId, onSelect, nowMs }: TimelineProps) {
  if (snapshots.length === 0) return null;
  const found = snapshots.findIndex((s) => s.id === selectedId);
  const index = found >= 0 ? found : snapshots.length - 1;
  const current = snapshots[index];
  if (!current) return null;

  const max = snapshots.length - 1;
  const progress = max === 0 ? 100 : (index / max) * 100;
  const oldest = snapshots[0];
  const newest = snapshots[max];
  const special = snapshots
    .map((snapshot, i) => ({ snapshot, ratio: max === 0 ? 0 : i / max }))
    .filter(
      ({ snapshot }) =>
        snapshot.is_safety_backup || snapshot.pinned || snapshot.source !== "watcher",
    );

  return (
    <section
      className="rounded-2xl border border-ink-700/80 bg-ink-850 p-4 shadow-panel"
      aria-label="Timeline snapshot"
    >
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
            <span className="font-mono text-2xl font-semibold leading-none tracking-tight text-ink-100 tabular-nums">
              {formatClock(current.created_at)}
            </span>
            <span className="text-sm text-ink-400">
              {formatDayLabel(current.created_at, nowMs)} · {relativeTime(current.created_at, nowMs)}
            </span>
          </div>
          <div className="mt-1 text-[11px] uppercase tracking-wider text-ink-400">
            Titik {index + 1} dari {snapshots.length} · {sourceLabel(current.source)}
            {isSnapshotSaved(current) ? " · Disimpan" : ""}
          </div>
        </div>
        <div className="flex flex-none items-center gap-1">
          <button
            type="button"
            title="Titik sebelumnya (lebih lama)"
            aria-label="Titik sebelumnya"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-ink-700 text-ink-300 transition hover:bg-ink-800 hover:text-ink-100 disabled:cursor-not-allowed disabled:opacity-35"
            disabled={index === 0}
            onClick={() => {
              const prev = snapshots[index - 1];
              if (prev) onSelect(prev.id);
            }}
          >
            <IconChevronLeft />
          </button>
          <button
            type="button"
            title="Titik berikutnya (lebih baru)"
            aria-label="Titik berikutnya"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-ink-700 text-ink-300 transition hover:bg-ink-800 hover:text-ink-100 disabled:cursor-not-allowed disabled:opacity-35"
            disabled={index === max}
            onClick={() => {
              const next = snapshots[index + 1];
              if (next) onSelect(next.id);
            }}
          >
            <IconChevronRight />
          </button>
        </div>
      </div>

      <div className="mt-3">
        <input
          type="range"
          className="timeline-range w-full"
          min={0}
          max={max}
          step={1}
          value={index}
          onChange={(event) => {
            const next = snapshots[Number(event.target.value)];
            if (next) onSelect(next.id);
          }}
          style={{ "--timeline-progress": `${progress}%` } as React.CSSProperties}
          aria-label="Geser untuk memilih titik waktu"
          aria-valuetext={`${formatClock(current.created_at)} — ${current.summary}`}
          disabled={max === 0}
        />
        {special.length > 0 && (
          <div className="relative mx-[10px] h-3" aria-hidden="true">
            {special.map(({ snapshot, ratio }) => (
              <button
                key={snapshot.id}
                type="button"
                tabIndex={-1}
                title={`${formatClock(snapshot.created_at)} · ${
                  snapshot.is_safety_backup
                    ? "Cadangan aman"
                    : snapshot.pinned
                      ? "Disimpan permanen"
                      : sourceLabel(snapshot.source)
                }`}
                className={cx(
                  "absolute top-0 h-1.5 w-1.5 -translate-x-1/2 rounded-full opacity-70 transition hover:scale-150 hover:opacity-100",
                  markerTone(snapshot),
                  snapshot.pinned && "ring-1 ring-amber-200/70",
                  snapshot.id === current.id && "scale-150 opacity-100 ring-2 ring-mint-500/30",
                )}
                style={{ left: `${ratio * 100}%` }}
                onClick={() => onSelect(snapshot.id)}
              />
            ))}
          </div>
        )}
      </div>

      <div className="mt-1.5 flex items-center justify-between text-[11px] text-ink-400">
        <span>
          Terlama · {formatClock(oldest.created_at)}
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="inline-block h-1.5 w-1.5 rounded-full bg-mint-400" /> manual/agent
          <span className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-amber-400" /> cadangan aman
          <span className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-amber-300 ring-1 ring-amber-200/70" /> disimpan
        </span>
        <span>
          Terbaru · {formatClock(newest.created_at)}
        </span>
      </div>
    </section>
  );
}
