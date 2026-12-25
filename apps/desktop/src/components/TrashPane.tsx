import { useMemo, useState } from "react";
import type { Snapshot } from "../types";
import { useT } from "../i18n";
import {
  KIND_MARKER,
  formatClock,
  formatDayLabel,
  isSnapshotSaved,
  kindLabel,
  kindTextClass,
  relativeTime,
  snapshotTitle,
  sourceLabel,
} from "../format";
import { useSnapshotDiff } from "../hooks/useSnapshotDiff";
import { Button, Spinner, cx } from "./ui";
import { FileDiff } from "./FileDiff";

export function TrashPane({
  snapshot,
  rootPath,
  busy,
  nowMs,
  onRestore,
  onPurge,
}: {
  snapshot: Snapshot | null;
  rootPath: string;
  busy: string | null;
  nowMs: number;
  onRestore: (snapshot: Snapshot) => void;
  onPurge: (snapshot: Snapshot) => void;
}) {
  const t = useT();
  const [openPath, setOpenPath] = useState<string | null>(null);

  const enabled = snapshot !== null;
  const diff = useSnapshotDiff(rootPath, snapshot?.id ?? 0, enabled);

  const changes = snapshot?.changes ?? [];
  const selectedChange = useMemo(
    () => changes.find((change) => change.rel_path === openPath) ?? null,
    [changes, openPath],
  );

  if (!snapshot) {
    return (
      <main className="flex min-h-0 min-w-0 flex-1 items-center justify-center p-8">
        <div className="flex w-full max-w-[440px] flex-col items-center gap-2 text-center">
          <h1 className="m-0 text-xl font-semibold leading-6">{t.trashEmptyTitle}</h1>
          <p className="m-0 text-muted">{t.trashEmptyBody}</p>
        </div>
      </main>
    );
  }

  const isBusy = busy !== null;
  const restoring = busy === "trash-restore";
  const purging = busy === "trash-purge";
  const saved = isSnapshotSaved(snapshot);
  const deletedAt = snapshot.deleted_at ?? snapshot.created_at;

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
            {saved && (
              <span className="text-accent-text" title={t.savedPoint} aria-label={t.savedPoint}>
                {" "}
                ★
              </span>
            )}
          </div>
          <div className="text-xs text-muted">
            {t.trashDeletedAt(relativeTime(deletedAt, nowMs, t))}
          </div>
        </div>
        <Button
          variant="primary"
          size="md"
          disabled={isBusy}
          onClick={() => onRestore(snapshot)}
        >
          {restoring && <Spinner className="h-3 w-3" />}
          {restoring ? t.trashRestoring : t.trashRestore}
        </Button>
        <Button
          variant="danger"
          size="md"
          disabled={isBusy}
          onClick={() => onPurge(snapshot)}
        >
          {purging && <Spinner className="h-3 w-3" />}
          {purging ? t.trashPurging : t.trashPurge}
        </Button>
      </div>

      {changes.length === 0 ? (
        <div className="flex min-h-0 flex-1 items-center justify-center p-6 text-center text-muted">
          {t.noChange}
        </div>
      ) : (
        <div className="flex min-h-0 min-w-0 flex-1">
          <div className="file-pane flex min-h-0 flex-none flex-col border-r border-line">
            <div className="flex h-8 flex-none items-center border-b border-line px-3 text-2xs font-semibold text-muted">
              {t.filesTab} ({changes.length})
            </div>
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
              {changes.map((change) => {
                const active = openPath === change.rel_path;
                return (
                  <div
                    key={change.rel_path}
                    className={cx("flex h-8 items-center px-3", active ? "bg-sel" : "hover:bg-panel")}
                  >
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
                        className={cx("flex-none font-mono font-bold", kindTextClass(change.kind))}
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
        </div>
      )}
    </main>
  );
}
