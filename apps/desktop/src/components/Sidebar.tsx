import { useCallback, useEffect, useMemo, useRef } from "react";
import type { Snapshot } from "../types";
import { useT } from "../i18n";
import {
  formatClock,
  formatDayLabel,
  isSnapshotSaved,
  snapshotTitle,
  sourceLabel,
} from "../format";
import { cx } from "./ui";

interface RailRow {
  snapshot: Snapshot;
  dayLabel: string | null;
}

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return Boolean(target.closest("input, textarea, select, [contenteditable]"));
}

export function Sidebar({
  visibleSnapshots,
  filter,
  selectedId,
  nowMs,
  onFilter,
  onSelect,
}: {
  visibleSnapshots: Snapshot[];
  filter: "all" | "saved";
  selectedId: number | null;
  nowMs: number;
  onFilter: (filter: "all" | "saved") => void;
  onSelect: (id: number) => void;
}) {
  const t = useT();
  const rows = useMemo<RailRow[]>(() => {
    const list: RailRow[] = [];
    let lastDay: string | null = null;
    for (const snapshot of visibleSnapshots) {
      const day = formatDayLabel(snapshot.created_at, nowMs, t);
      list.push({ snapshot, dayLabel: day === lastDay ? null : day });
      lastDay = day;
    }
    return list;
  }, [visibleSnapshots, nowMs, t]);

  const selectedIndex = useMemo(
    () => rows.findIndex((row) => row.snapshot.id === selectedId),
    [rows, selectedId],
  );

  const rowRefs = useRef(new Map<number, HTMLButtonElement>());
  const rowsRef = useRef(rows);
  rowsRef.current = rows;
  const selectedIndexRef = useRef(selectedIndex);
  selectedIndexRef.current = selectedIndex;
  const onSelectRef = useRef(onSelect);
  onSelectRef.current = onSelect;

  const move = useCallback((delta: number) => {
    const list = rowsRef.current;
    if (list.length === 0) return;
    const current = selectedIndexRef.current;
    const base = current < 0 ? 0 : current;
    const next = Math.min(list.length - 1, Math.max(0, base + delta));
    const row = list[next];
    if (!row) return;
    onSelectRef.current(row.snapshot.id);
    const el = rowRefs.current.get(row.snapshot.id);
    if (el) {
      el.focus({ preventScroll: true });
      el.scrollIntoView({ block: "nearest" });
    }
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      if (event.defaultPrevented) return;
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (isTypingTarget(event.target)) return;
      if (event.target instanceof Element && event.target.closest('[role="dialog"], [role="menu"], [role="listbox"]')) {
        return;
      }
      if (document.querySelector('[role="dialog"]')) return;
      event.preventDefault();
      move(event.key === "ArrowUp" ? -1 : 1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [move]);

  return (
    <aside className="side-pane flex min-h-0 flex-none flex-col border-r border-line bg-panel">
      <div className="flex flex-none border-b border-line" role="tablist" aria-label={t.filterLabel}>
        <button
          type="button"
          role="tab"
          aria-selected={filter === "all"}
          onClick={() => onFilter("all")}
          className={cx(
            "focus-inset h-10 flex-1 border-b-2 font-semibold transition-colors",
            filter === "all" ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.all}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={filter === "saved"}
          onClick={() => onFilter("saved")}
          className={cx(
            "focus-inset h-10 flex-1 border-b-2 font-semibold transition-colors",
            filter === "saved" ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.saved}
        </button>
      </div>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
        {rows.map((row, index) => {
            const snapshot = row.snapshot;
            const isSelected = index === selectedIndex;
            const isLast = index === rows.length - 1;
            const above =
              index === 0 ? "transparent" : index <= selectedIndex ? "var(--accent)" : "var(--line2)";
            const below = isLast
              ? "transparent"
              : index < selectedIndex
                ? "var(--accent)"
                : "var(--line2)";
            const willUndo = selectedIndex >= 0 && index < selectedIndex;
            const saved = isSnapshotSaved(snapshot);
            return (
              <div key={snapshot.id}>
                {row.dayLabel && (
                  <div className="px-3.5 pb-1 pt-2.5 text-2xs font-semibold text-muted">
                    {row.dayLabel}
                  </div>
                )}
                <button
                  type="button"
                  ref={(el) => {
                    if (el) rowRefs.current.set(snapshot.id, el);
                    else rowRefs.current.delete(snapshot.id);
                  }}
                  aria-current={isSelected ? "true" : undefined}
                  onClick={() => onSelect(snapshot.id)}
                  className={cx(
                    "focus-inset flex w-full items-stretch gap-3 px-3.5 text-left text-fg",
                    isSelected ? "bg-sel" : "bg-transparent hover:bg-sel",
                  )}
                >
                  <span className="flex w-3 flex-none flex-col items-center" aria-hidden="true">
                    <span className="h-[13px] w-0.5 flex-none" style={{ background: above }} />
                    <span
                      className="h-2.5 w-2.5 flex-none box-border rounded-full border-2"
                      style={{
                        borderColor: index <= selectedIndex ? "var(--accent)" : "var(--line2)",
                        background: isSelected ? "var(--accent)" : "var(--panel)",
                      }}
                    />
                    <span className="w-0.5 flex-1" style={{ background: below }} />
                  </span>
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5 py-2">
                    <span className="flex items-center justify-between gap-2">
                      <b className="font-semibold tabular-nums">{formatClock(snapshot.created_at)}</b>
                      <span className="flex flex-none items-center gap-1 text-2xs leading-4 text-muted">
                        {saved && (
                          <span className="text-accent-text" title={t.savedPoint} aria-label={t.savedPoint}>
                            ★
                          </span>
                        )}
                        {sourceLabel(snapshot.source, t)}
                      </span>
                    </span>
                    <span className="truncate">{snapshotTitle(snapshot, t)}</span>
                    {willUndo && (
                      <span className="text-2xs font-semibold text-accent-text">↺ {t.willUndo}</span>
                    )}
                  </span>
                </button>
              </div>
            );
          })}
      </div>
    </aside>
  );
}
