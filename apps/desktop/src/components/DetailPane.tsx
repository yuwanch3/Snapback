import { useMemo, useState } from "react";
import type { RunInfo, Snapshot } from "../types";
import { useT } from "../i18n";
import {
  KIND_MARKER,
  formatClock,
  formatDayLabel,
  kindLabel,
  kindTextClass,
  shortHead,
  snapshotTitle,
  sourceLabel,
} from "../format";
import type { DetailTab } from "../hooks/useSnapback";
import { useSnapshotDiff } from "../hooks/useSnapshotDiff";
import { Button, Spinner, cx } from "./ui";
import { FileDiff } from "./FileDiff";
import { SessionsTab } from "./SessionsTab";
import { IconBranch } from "./icons";

export function DetailPane({
  snapshot,
  rootPath,
  runs,
  busy,
  restoring,
  nowMs,
  detailTab,
  onTabChange,
  onTogglePinned,
  onOpenRename,
  onTrashSnapshot,
  onRequestFullRestore,
  onRequestFilesRestore,
  onUndoRun,
}: {
  snapshot: Snapshot;
  rootPath: string;
  runs: RunInfo[];
  busy: string | null;
  restoring: boolean;
  nowMs: number;
  detailTab: DetailTab;
  onTabChange: (tab: DetailTab) => void;
  onTogglePinned: (snapshot: Snapshot) => void;
  onOpenRename: (snapshot: Snapshot) => void;
  onTrashSnapshot: (snapshot: Snapshot) => void;
  onRequestFullRestore: (snapshot: Snapshot) => void;
  onRequestFilesRestore: (snapshot: Snapshot, relPaths: string[]) => void;
  onUndoRun: (run: RunInfo, files?: string[]) => void;
}) {
  const t = useT();
  const [picked, setPicked] = useState<Set<string>>(() => new Set());
  const [openPath, setOpenPath] = useState<string | null>(null);

  const changes = snapshot.changes;
  const pickedPaths = useMemo(
    () => changes.filter((change) => picked.has(change.rel_path)).map((change) => change.rel_path),
    [changes, picked],
  );
  const pickedCount = pickedPaths.length;
  const allPicked = changes.length > 0 && pickedCount === changes.length;

  const selectedChange = useMemo(
    () => changes.find((change) => change.rel_path === openPath) ?? null,
    [changes, openPath],
  );

  const diff = useSnapshotDiff(rootPath, snapshot.id, detailTab === "files");
  const isBusy = busy !== null;

  const togglePicked = (rel: string, next: boolean) => {
    setPicked((prev) => {
      const updated = new Set(prev);
      if (next) updated.add(rel);
      else updated.delete(rel);
      return updated;
    });
  };

  const toggleAllPicked = () => {
    if (allPicked) setPicked(new Set());
    else setPicked(new Set(changes.map((change) => change.rel_path)));
  };

  const restoreClick = () => {
    if (pickedCount > 0) onRequestFilesRestore(snapshot, pickedPaths);
    else onRequestFullRestore(snapshot);
  };

  const restoreLabel = restoring
    ? t.restoring
    : pickedCount > 0
      ? t.restoreN(pickedCount)
      : t.restore;

  return (
    <main className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex flex-none flex-wrap items-center gap-3 border-b border-line px-5 py-3.5">
        <div className="min-w-0 flex-[1_1_260px]">
          <h1 className="m-0 break-words text-xl font-semibold leading-6 text-fg [overflow-wrap:anywhere]">
            {snapshotTitle(snapshot, t)}
          </h1>
          <div className="text-sm text-muted">
            {formatDayLabel(snapshot.created_at, nowMs, t)}, {formatClock(snapshot.created_at)}{" "}
            · {sourceLabel(snapshot.source, t)}
            {(snapshot.git_branch || snapshot.git_head) && (
              <>
                {" · "}
                <span
                  className="inline-flex items-center gap-1 align-[-2px]"
                  title={
                    snapshot.git_branch
                      ? t.snapshotBranchTitle(snapshot.git_branch, snapshot.git_head)
                      : t.snapshotDetachedTitle(snapshot.git_head ?? "")
                  }
                >
                  <IconBranch className="h-3 w-3" />
                  {snapshot.git_branch ?? t.branchDetachedShort(shortHead(snapshot.git_head))}
                </span>
              </>
            )}
          </div>
        </div>
        <Button
          variant="secondary"
          size="md"
          disabled={isBusy}
          aria-pressed={snapshot.pinned}
          title={snapshot.pinned ? t.unsavePointTitle : t.savePointTitle}
          onClick={() => onTogglePinned(snapshot)}
        >
          {busy === "pin" ? (
            <Spinner className="h-3 w-3" />
          ) : (
            <span aria-hidden="true" className={snapshot.pinned ? "text-accent-text" : undefined}>
              {snapshot.pinned ? "★" : "☆"}
            </span>
          )}
          {snapshot.pinned ? t.savedPoint : t.savePoint}
        </Button>
        <Button
          variant="secondary"
          size="md"
          disabled={isBusy}
          onClick={() => onOpenRename(snapshot)}
        >
          {t.renamePoint}
        </Button>
        <Button
          variant="danger"
          size="md"
          disabled={isBusy}
          title={t.deletePointTitle}
          onClick={() => onTrashSnapshot(snapshot)}
        >
          {busy === "trash" && <Spinner className="h-3 w-3" />}
          {t.deletePoint}
        </Button>
        <Button
          variant="primary"
          size="md"
          data-restore-trigger=""
          disabled={isBusy}
          onClick={restoreClick}
        >
          {restoring && <Spinner className="h-3 w-3" />}
          {restoreLabel}
        </Button>
      </div>

      <div
        role="tablist"
        aria-label={t.filesTab}
        className="flex h-9 flex-none gap-5 border-b border-line px-5"
      >
        <button
          type="button"
          role="tab"
          aria-selected={detailTab === "files"}
          onClick={() => onTabChange("files")}
          className={cx(
            "focus-inset h-full border-b-2 font-semibold transition-colors",
            detailTab === "files"
              ? "border-accent text-fg"
              : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.filesTab} ({changes.length})
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={detailTab === "runs"}
          onClick={() => onTabChange("runs")}
          className={cx(
            "focus-inset h-full border-b-2 font-semibold transition-colors",
            detailTab === "runs"
              ? "border-accent text-fg"
              : "border-transparent text-muted hover:text-fg",
          )}
        >
          {t.sessionsTab} ({runs.length})
        </button>
      </div>

      {detailTab === "files" ? (
        <div role="tabpanel" className="flex min-h-0 min-w-0 flex-1">
          {changes.length === 0 ? (
            <div className="flex min-h-0 flex-1 items-center justify-center p-6 text-center text-muted">
              {t.noChange}
            </div>
          ) : (
            <>
              <div className="file-pane flex min-h-0 flex-none flex-col border-r border-line">
                <div className="flex flex-none items-center justify-between gap-2 border-b border-line px-3 py-1.5">
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={toggleAllPicked}
                    className="text-2xs font-semibold text-accent-text hover:underline disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {allPicked ? t.clearSelection : t.selectAll}
                  </button>
                  {pickedCount > 0 && (
                    <span className="truncate text-2xs text-muted">
                      {t.runPickedCount(pickedCount)}
                    </span>
                  )}
                </div>
                <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
                  {changes.map((change) => {
                    const active = openPath === change.rel_path;
                    const checked = picked.has(change.rel_path);
                    return (
                      <div
                        key={change.rel_path}
                        className={cx(
                          "flex h-8 items-center gap-2 px-3",
                          active ? "bg-sel" : "hover:bg-panel",
                        )}
                      >
                        <input
                          type="checkbox"
                          className="m-0 h-[15px] w-[15px] flex-none"
                          checked={checked}
                          disabled={isBusy}
                          aria-label={change.rel_path}
                          onChange={(event) =>
                            togglePicked(change.rel_path, event.target.checked)
                          }
                        />
                        <button
                          type="button"
                          title={change.rel_path}
                          onClick={() => setOpenPath(change.rel_path)}
                          className="focus-inset flex h-8 min-w-0 flex-1 items-center gap-2 text-left text-fg"
                        >
                          <span className="min-w-0 flex-1 truncate">{change.rel_path}</span>
                          <span
                            aria-hidden="true"
                            title={kindLabel(change.kind, t)}
                            className={cx(
                              "flex-none font-mono font-bold",
                              kindTextClass(change.kind),
                            )}
                          >
                            {KIND_MARKER[change.kind]}
                          </span>
                          <span className="sr-only">{kindLabel(change.kind, t)}</span>
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>
              <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                <FileDiff
                  snapshot={snapshot}
                  file={selectedChange}
                  status={diff.status}
                  data={diff.data}
                  error={diff.error}
                  onRetry={diff.retry}
                />
              </div>
            </>
          )}
        </div>
      ) : (
        <div role="tabpanel" className="flex min-h-0 min-w-0 flex-1 flex-col">
          <SessionsTab
            runs={runs}
            busy={isBusy}
            nowMs={nowMs}
            onUndoRun={onUndoRun}
          />
        </div>
      )}
    </main>
  );
}
