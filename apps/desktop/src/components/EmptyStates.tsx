import { useT } from "../i18n";
import { Button, Spinner } from "./ui";

export function NoProjectView({
  busy,
  onPickFolder,
}: {
  busy: boolean;
  onPickFolder: () => void;
}) {
  const t = useT();
  return (
    <main className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-8">
      <div className="flex w-full max-w-[620px] flex-col gap-4">
        <h1 className="m-0 text-2xl font-semibold leading-8">{t.emptyTitle}</h1>
        <p className="m-0 text-[15px] leading-[23px] text-muted">{t.emptyBody}</p>
        <button
          type="button"
          disabled={busy}
          onClick={onPickFolder}
          className="flex h-[148px] w-full flex-col items-center justify-center gap-3 rounded-lg border border-dashed border-line2 bg-panel px-4 text-fg hover:border-accent focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
        >
          <span>{t.drop}</span>
          <span className="inline-flex items-center gap-2 rounded-md bg-accent px-4 py-[7px] font-semibold text-on-accent">
            {busy && <Spinner className="h-3 w-3" />}
            {t.pick}
          </span>
        </button>
        <p className="m-0 text-muted">{t.emptyNote}</p>
      </div>
    </main>
  );
}

export function NoSnapshotsView({
  watched,
  busy,
  onCheckpoint,
  onResumeWatch,
}: {
  watched: boolean;
  busy: string | null;
  onCheckpoint: () => void;
  onResumeWatch: () => void;
}) {
  const t = useT();
  return (
    <main className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-8">
      <div className="flex w-full max-w-[460px] flex-col items-center gap-3 text-center">
        <h1 className="m-0 text-xl font-semibold leading-6">{t.noSnapshotsTitle}</h1>
        <p className="m-0 text-muted">
          {watched ? t.noSnapshotsWatched : t.noSnapshotsPaused}
        </p>
        <div className="mt-1 flex flex-wrap items-center justify-center gap-2">
          {!watched && (
            <Button
              variant="secondary"
              size="md"
              disabled={busy === "watch"}
              onClick={onResumeWatch}
            >
              {busy === "watch" && <Spinner className="h-3 w-3" />}
              {t.resumeWatching}
            </Button>
          )}
          <Button
            variant="primary"
            size="md"
            disabled={busy === "checkpoint"}
            onClick={onCheckpoint}
          >
            {busy === "checkpoint" && <Spinner className="h-3 w-3" />}
            + {t.checkpoint}
          </Button>
        </div>
      </div>
    </main>
  );
}

export function LoadingView({ name }: { name: string }) {
  const t = useT();
  return (
    <main className="flex min-h-0 flex-1 items-center justify-center p-8 text-muted">
      <span className="inline-flex items-center gap-2">
        <Spinner />
        {t.loadingHistory(name)}
      </span>
    </main>
  );
}

export function FatalView({ message }: { message: string }) {
  const t = useT();
  return (
    <main className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-8">
      <div className="flex w-full max-w-[560px] flex-col gap-3">
        <h1 className="m-0 text-xl font-semibold leading-6">{t.fatalTitle}</h1>
        <p className="m-0 break-all text-xs text-muted [overflow-wrap:anywhere]">{message}</p>
        <p className="m-0 text-muted">{t.fatalHint}</p>
        <div>
          <Button variant="primary" size="md" onClick={() => window.location.reload()}>
            {t.reload}
          </Button>
        </div>
      </div>
    </main>
  );
}

export function DragOverlay() {
  const t = useT();
  return (
    <div className="pointer-events-none fixed inset-0 z-[70] flex items-center justify-center bg-bg p-4">
      <div className="flex h-full w-full flex-col items-center justify-center gap-2 rounded-lg border-2 border-dashed border-accent text-center">
        <div className="text-xl font-semibold leading-6">{t.dragOverlayTitle}</div>
        <div className="text-muted">{t.dragOverlaySub}</div>
      </div>
    </div>
  );
}
