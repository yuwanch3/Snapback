import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Snapshot } from "../types";
import { useT } from "../i18n";
import {
  formatClock,
  formatDayLabel,
  formatRangeSpan,
  isSnapshotSaved,
  localDateKey,
  relativeTime,
  snapshotTitle,
  sourceLabel,
} from "../format";
import type { HistoryFilter } from "../hooks/useSnapback";
import { cx } from "./ui";
import { IconChevronDown, IconPlus } from "./icons";
import { TimelineRangeDialog, type TimelineRange } from "./TimelineRangeDialog";

const STORAGE_PREFIX = "snapback.timeline.v1.";

interface TimelinePrefs {
  collapsed: Record<string, boolean>;
  ranges: TimelineRange[];
}

interface TimelineSection {
  key: string;
  kind: "day" | "range";
  label: string;
  span: string | null;
  defaultCollapsed: boolean;
  snapshots: Snapshot[];
}

function emptyPrefs(): TimelinePrefs {
  return { collapsed: {}, ranges: [] };
}

function parseRange(value: unknown): TimelineRange | null {
  if (!value || typeof value !== "object") return null;
  const item = value as Record<string, unknown>;
  if (typeof item.id !== "string" || !item.id) return null;
  if (typeof item.name !== "string") return null;
  if (typeof item.startMs !== "number" || !Number.isFinite(item.startMs)) return null;
  if (typeof item.endMs !== "number" || !Number.isFinite(item.endMs)) return null;
  if (item.endMs < item.startMs) return null;
  return { id: item.id, name: item.name, startMs: item.startMs, endMs: item.endMs };
}

function loadTimelinePrefs(projectKey: string): TimelinePrefs {
  try {
    const raw = window.localStorage.getItem(STORAGE_PREFIX + projectKey);
    if (!raw) return emptyPrefs();
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return emptyPrefs();
    const data = parsed as { collapsed?: unknown; ranges?: unknown };
    const collapsed: Record<string, boolean> = {};
    if (data.collapsed && typeof data.collapsed === "object") {
      for (const [key, value] of Object.entries(data.collapsed)) {
        if (typeof value === "boolean") collapsed[key] = value;
      }
    }
    const ranges: TimelineRange[] = [];
    if (Array.isArray(data.ranges)) {
      for (const entry of data.ranges) {
        const range = parseRange(entry);
        if (range) ranges.push(range);
      }
    }
    return { collapsed, ranges };
  } catch {
    return emptyPrefs();
  }
}

function saveTimelinePrefs(projectKey: string, prefs: TimelinePrefs): void {
  try {
    window.localStorage.setItem(STORAGE_PREFIX + projectKey, JSON.stringify(prefs));
  } catch {
    // Storage may be unavailable; the timeline still works for this session.
  }
}

function TimelineGroupHeader({
  label,
  span,
  collapsed,
  range,
  onToggle,
}: {
  label: string;
  span: string | null;
  collapsed: boolean;
  range: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  const actionLabel = collapsed ? t.timelineExpand : t.timelineCollapse;
  return (
    <button
      type="button"
      aria-expanded={!collapsed}
      aria-label={`${actionLabel}: ${label}`}
      title={actionLabel}
      onClick={onToggle}
      className="focus-inset flex w-full items-start gap-1.5 px-3.5 pb-1 pt-2.5 text-left text-2xs font-semibold text-muted hover:text-fg"
    >
      <IconChevronDown
        className={cx(
          "mt-0.5 h-3 w-3 flex-none transition-transform",
          collapsed && "-rotate-90",
        )}
      />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className={cx("truncate", range && "text-accent-text")}>{label}</span>
        {span && (
          <span className="truncate font-normal tabular-nums text-muted">{span}</span>
        )}
      </span>
    </button>
  );
}

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return Boolean(target.closest("input, textarea, select, [contenteditable]"));
}

export function Sidebar({
  projectKey,
  visibleSnapshots,
  trashedSnapshots,
  filter,
  selectedId,
  selectedTrashId,
  nowMs,
  onFilter,
  onSelect,
  onSelectTrash,
}: {
  projectKey: string;
  visibleSnapshots: Snapshot[];
  trashedSnapshots: Snapshot[];
  filter: HistoryFilter;
  selectedId: number | null;
  selectedTrashId: number | null;
  nowMs: number;
  onFilter: (filter: HistoryFilter) => void;
  onSelect: (id: number) => void;
  onSelectTrash: (id: number) => void;
}) {
  const t = useT();
  // The parent remounts Sidebar with `key={projectKey}`, so local state starts
  // from this project's stored timeline preferences.
  const [prefs, setPrefs] = useState<TimelinePrefs>(() => loadTimelinePrefs(projectKey));
  const [rangeDialogOpen, setRangeDialogOpen] = useState(false);

  useEffect(() => {
    saveTimelinePrefs(projectKey, prefs);
  }, [projectKey, prefs]);

  const updatePrefs = useCallback((updater: (prev: TimelinePrefs) => TimelinePrefs) => {
    setPrefs(updater);
  }, []);

  const toggleSection = useCallback(
    (section: TimelineSection) => {
      updatePrefs((prev) => {
        const current = prev.collapsed[section.key] ?? section.defaultCollapsed;
        return {
          ...prev,
          collapsed: { ...prev.collapsed, [section.key]: !current },
        };
      });
    },
    [updatePrefs],
  );

  const handleAddRange = useCallback(
    (range: TimelineRange) => {
      updatePrefs((prev) => ({ ...prev, ranges: [...prev.ranges, range] }));
    },
    [updatePrefs],
  );

  const handleDeleteRange = useCallback(
    (id: string) => {
      updatePrefs((prev) => {
        const collapsed = { ...prev.collapsed };
        delete collapsed[`range:${id}`];
        return {
          collapsed,
          ranges: prev.ranges.filter((range) => range.id !== id),
        };
      });
    },
    [updatePrefs],
  );

  const timelineSections = useMemo<TimelineSection[]>(() => {
    const sections: TimelineSection[] = [];
    for (const snapshot of visibleSnapshots) {
      const ts = snapshot.created_at;
      const range = prefs.ranges.find((item) => ts >= item.startMs && ts <= item.endMs);
      const key = range ? `range:${range.id}` : `day:${localDateKey(ts)}`;
      const last = sections[sections.length - 1];
      if (last && last.key === key) {
        last.snapshots.push(snapshot);
        continue;
      }
      if (range) {
        sections.push({
          key,
          kind: "range",
          label: range.name.trim() || t.timelineRangeDefaultName,
          span: formatRangeSpan(range.startMs, range.endMs, t),
          defaultCollapsed: true,
          snapshots: [snapshot],
        });
      } else {
        sections.push({
          key,
          kind: "day",
          label: formatDayLabel(ts, nowMs, t),
          span: null,
          defaultCollapsed: false,
          snapshots: [snapshot],
        });
      }
    }
    return sections;
  }, [visibleSnapshots, nowMs, prefs.ranges, t]);

  const trashMode = filter === "trash";

  const navSnapshots = useMemo<Snapshot[]>(() => {
    if (trashMode) return trashedSnapshots;
    const list: Snapshot[] = [];
    for (const section of timelineSections) {
      const collapsed = prefs.collapsed[section.key] ?? section.defaultCollapsed;
      if (!collapsed) list.push(...section.snapshots);
    }
    return list;
  }, [trashMode, trashedSnapshots, timelineSections, prefs.collapsed]);

  const visibleIndexById = useMemo(() => {
    const map = new Map<number, number>();
    navSnapshots.forEach((snapshot, index) => map.set(snapshot.id, index));
    return map;
  }, [navSnapshots]);

  const activeSelectedId = trashMode ? selectedTrashId : selectedId;
  const selectedIndex = useMemo(
    () => navSnapshots.findIndex((snapshot) => snapshot.id === activeSelectedId),
    [navSnapshots, activeSelectedId],
  );

  const rowRefs = useRef(new Map<number, HTMLButtonElement>());
  const rowsRef = useRef(navSnapshots);
  rowsRef.current = navSnapshots;
  const selectedIndexRef = useRef(selectedIndex);
  selectedIndexRef.current = selectedIndex;
  const onSelectRef = useRef(onSelect);
  onSelectRef.current = onSelect;
  const onSelectTrashRef = useRef(onSelectTrash);
  onSelectTrashRef.current = onSelectTrash;
  const trashModeRef = useRef(trashMode);
  trashModeRef.current = trashMode;

  const move = useCallback((delta: number) => {
    const list = rowsRef.current;
    if (list.length === 0) return;
    const current = selectedIndexRef.current;
    const base = current < 0 ? 0 : current;
    const next = Math.min(list.length - 1, Math.max(0, base + delta));
    const snapshot = list[next];
    if (!snapshot) return;
    if (trashModeRef.current) onSelectTrashRef.current(snapshot.id);
    else onSelectRef.current(snapshot.id);
    const el = rowRefs.current.get(snapshot.id);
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
      if (
        event.target instanceof Element &&
        event.target.closest('[role="dialog"], [role="menu"], [role="listbox"]')
      ) {
        return;
      }
      if (document.querySelector('[role="dialog"]')) return;
      event.preventDefault();
      move(event.key === "ArrowUp" ? -1 : 1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [move]);

  const tabs: Array<{ id: HistoryFilter; label: string }> = [
    { id: "all", label: t.all },
    { id: "saved", label: t.saved },
    { id: "trash", label: t.trashTab },
  ];

  const renderSnapshot = (
    snapshot: Snapshot,
    index: number,
    total: number,
    trash: boolean,
  ) => {
    const isSelected = index === selectedIndex;
    const isLast = index === total - 1;
    const above =
      index === 0 ? "transparent" : index <= selectedIndex ? "var(--accent)" : "var(--line2)";
    const below = isLast
      ? "transparent"
      : index < selectedIndex
        ? "var(--accent)"
        : "var(--line2)";
    const willUndo = !trash && selectedIndex >= 0 && index < selectedIndex;
    const saved = isSnapshotSaved(snapshot);
    return (
      <div key={snapshot.id}>
        <button
          type="button"
          ref={(el) => {
            if (el) rowRefs.current.set(snapshot.id, el);
            else rowRefs.current.delete(snapshot.id);
          }}
          aria-current={isSelected ? "true" : undefined}
          onClick={() => (trash ? onSelectTrash(snapshot.id) : onSelect(snapshot.id))}
          className={cx(
            "focus-inset flex w-full items-stretch gap-3 px-3.5 text-left text-fg",
            isSelected ? "bg-sel" : "bg-transparent hover:bg-sel",
          )}
        >
          {trash ? (
            <span className="flex w-3 flex-none flex-col items-center" aria-hidden="true">
              <span
                className="mt-[13px] h-2.5 w-2.5 flex-none box-border rounded-full border-2"
                style={{
                  borderColor: isSelected ? "var(--accent)" : "var(--line2)",
                  background: isSelected ? "var(--accent)" : "var(--panel)",
                }}
              />
            </span>
          ) : (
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
          )}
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
            {trash && (
              <span className="truncate text-2xs text-muted">
                {t.trashDeletedAt(
                  relativeTime(snapshot.deleted_at ?? snapshot.created_at, nowMs, t),
                )}
              </span>
            )}
            {willUndo && (
              <span className="text-2xs font-semibold text-accent-text">↺ {t.willUndo}</span>
            )}
          </span>
        </button>
      </div>
    );
  };

  return (
    <>
      <aside className="side-pane flex min-h-0 flex-none flex-col border-r border-line bg-panel">
        <div className="flex flex-none border-b border-line" role="tablist" aria-label={t.filterLabel}>
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={filter === tab.id}
              onClick={() => onFilter(tab.id)}
              className={cx(
                "focus-inset h-10 flex-1 border-b-2 px-1 font-semibold transition-colors",
                filter === tab.id
                  ? "border-accent text-fg"
                  : "border-transparent text-muted hover:text-fg",
              )}
            >
              {tab.label}
            </button>
          ))}
        </div>

        {!trashMode && (
          <div className="flex flex-none items-center justify-end border-b border-line px-2 py-1">
            <button
              type="button"
              onClick={() => setRangeDialogOpen(true)}
              className="focus-inset inline-flex items-center gap-1 rounded-md px-2 py-1 text-2xs font-semibold text-muted hover:bg-sel hover:text-fg"
            >
              <IconPlus className="h-3 w-3" />
              {t.timelineAddSeparator}
            </button>
          </div>
        )}

        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
          {trashMode && navSnapshots.length === 0 && (
            <div className="flex flex-col gap-1 px-3.5 py-6 text-sm text-muted">
              <span className="font-semibold text-fg">{t.trashEmptyTitle}</span>
              <span>{t.trashEmptyBody}</span>
            </div>
          )}

          {!trashMode &&
            timelineSections.map((section, sectionIndex) => {
              const collapsed =
                prefs.collapsed[section.key] ?? section.defaultCollapsed;
              return (
                <div key={`${section.key}:${sectionIndex}`}>
                  <TimelineGroupHeader
                    label={section.label}
                    span={section.span}
                    collapsed={collapsed}
                    range={section.kind === "range"}
                    onToggle={() => toggleSection(section)}
                  />
                  {!collapsed &&
                    section.snapshots.map((snapshot) =>
                      renderSnapshot(
                        snapshot,
                        visibleIndexById.get(snapshot.id) ?? 0,
                        navSnapshots.length,
                        false,
                      ),
                    )}
                </div>
              );
            })}

          {trashMode &&
            navSnapshots.map((snapshot, index) =>
              renderSnapshot(snapshot, index, navSnapshots.length, true),
            )}
        </div>
      </aside>

      {rangeDialogOpen && (
        <TimelineRangeDialog
          ranges={prefs.ranges}
          nowMs={nowMs}
          onAdd={handleAddRange}
          onDelete={handleDeleteRange}
          onClose={() => setRangeDialogOpen(false)}
        />
      )}
    </>
  );
}
