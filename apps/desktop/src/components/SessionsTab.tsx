import { useEffect, useMemo, useState } from "react";
import type { RunInfo } from "../types";
import { useT } from "../i18n";
import {
  KIND_MARKER,
  formatClock,
  formatDayLabel,
  kindLabel,
  kindTextClass,
} from "../format";
import { Button, cx } from "./ui";

function RunRow({
  run,
  busy,
  nowMs,
  onUndoRun,
}: {
  run: RunInfo;
  busy: boolean;
  nowMs: number;
  onUndoRun: (run: RunInfo, files?: string[]) => void;
}) {
  const t = useT();
  const [showFiles, setShowFiles] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());

  useEffect(() => {
    setPicked(new Set());
  }, [run.id, run.ended_at, run.active]);

  const files = run.touched_files;
  const pickedCount = files.filter((file) => picked.has(file.rel_path)).length;
  const allPicked = files.length > 0 && pickedCount === files.length;
  const endClock = run.ended_at ? formatClock(run.ended_at) : t.runNow;
  const day = formatDayLabel(run.started_at, nowMs, t);

  const toggle = (rel: string, next: boolean) => {
    setPicked((prev) => {
      const updated = new Set(prev);
      if (next) updated.add(rel);
      else updated.delete(rel);
      return updated;
    });
  };

  const toggleAll = () => {
    if (allPicked) setPicked(new Set());
    else setPicked(new Set(files.map((file) => file.rel_path)));
  };

  return (
    <div
      className={cx(
        "rounded-lg border bg-bg",
        run.active ? "border-accent" : "border-line",
      )}
    >
      <div className="flex flex-wrap items-center gap-3 px-3.5 py-3">
        <div className="min-w-0 flex-[1_1_240px]">
          <div className="flex flex-wrap items-center gap-2">
            <b className="break-all font-semibold">{run.actor}</b>
            {run.parent_run_id && <span className="text-xs text-muted">{t.runSubagent}</span>}
            {run.active && (
              <span className="inline-flex items-center gap-1.5 text-2xs font-semibold text-add">
                <span className="h-1.5 w-1.5 flex-none rounded-full bg-add" aria-hidden="true" />
                {t.runActive}
              </span>
            )}
          </div>
          {run.task_summary && (
            <div className="break-words text-fg [overflow-wrap:anywhere]">{run.task_summary}</div>
          )}
          <div className="text-xs leading-[18px] text-muted">
            {day}, {formatClock(run.started_at)}–{endClock} ·{" "}
            {files.length === 0 ? t.runFilesNone : t.runFiles(files.length)}
          </div>
        </div>
        {files.length > 0 && (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              aria-expanded={showFiles}
              onClick={() => setShowFiles((value) => !value)}
            >
              {showFiles ? t.runHideFiles : t.runPickFiles}
            </Button>
            <Button
              variant="danger"
              size="sm"
              disabled={busy}
              title={t.runUndoTitle}
              onClick={() => onUndoRun(run)}
            >
              {t.runUndo}
            </Button>
          </div>
        )}
      </div>

      {showFiles && files.length > 0 && (
        <div className="border-t border-line px-3.5 py-2">
          <div className="flex flex-wrap items-center justify-between gap-2 pb-1 text-2xs text-muted">
            <span>{t.runPickHint}</span>
            <button
              type="button"
              onClick={toggleAll}
              className="flex-none font-semibold text-accent-text hover:underline"
            >
              {allPicked ? t.clearSelection : t.selectAll}
            </button>
          </div>
          {files.map((change) => (
            <label
              key={change.rel_path}
              className="flex h-8 items-center gap-2 text-sm"
              title={change.rel_path}
            >
              <input
                type="checkbox"
                className="m-0 h-[15px] w-[15px] flex-none"
                checked={picked.has(change.rel_path)}
                disabled={busy}
                onChange={(event) => toggle(change.rel_path, event.target.checked)}
              />
              <span
                aria-hidden="true"
                className={cx(
                  "w-4 flex-none text-center font-mono font-bold",
                  kindTextClass(change.kind),
                )}
              >
                {KIND_MARKER[change.kind]}
              </span>
              <span className="min-w-0 flex-1 truncate">{change.rel_path}</span>
              <span className="sr-only">{kindLabel(change.kind, t)}</span>
            </label>
          ))}
          <div className="flex flex-wrap items-center justify-end gap-2 pt-2">
            <span className="mr-auto text-2xs text-muted">
              {pickedCount > 0 ? t.runPickedCount(pickedCount) : ""}
            </span>
            <Button
              variant="secondary"
              size="xs"
              disabled={busy || pickedCount === 0}
              onClick={() =>
                onUndoRun(
                  run,
                  files.filter((file) => picked.has(file.rel_path)).map((file) => file.rel_path),
                )
              }
            >
              {t.runUndoPicked(pickedCount)}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

export function SessionsTab({
  runs,
  busy,
  nowMs,
  onUndoRun,
}: {
  runs: RunInfo[];
  busy: boolean;
  nowMs: number;
  onUndoRun: (run: RunInfo, files?: string[]) => void;
}) {
  const t = useT();
  const ordered = useMemo(
    () =>
      [...runs].sort(
        (a, b) => Number(b.active) - Number(a.active) || b.started_at - a.started_at,
      ),
    [runs],
  );

  if (ordered.length === 0) {
    return (
      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <p className="m-0 max-w-[760px] text-muted">{t.sessionsEmpty}</p>
      </div>
    );
  }

  return (
    <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
      <div className="flex max-w-[760px] flex-col gap-3">
        {ordered.map((run) => (
          <RunRow key={run.id} run={run} busy={busy} nowMs={nowMs} onUndoRun={onUndoRun} />
        ))}
      </div>
    </div>
  );
}
