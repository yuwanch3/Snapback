import type { ConflictFile, GitStatus } from "../types";
import { useT } from "../i18n";
import { formatActivityAgo } from "../format";
import { Button, Modal, Spinner } from "./ui";

export function ConflictDialog({
  conflicts,
  actor,
  busy,
  onCancel,
  onForce,
}: {
  conflicts: ConflictFile[];
  actor?: string;
  busy: boolean;
  onCancel: () => void;
  onForce: () => void;
}) {
  const t = useT();
  const reason = actor ? t.conflictWhyActor(actor) : t.conflictWhyGeneric;

  return (
    <Modal
      title={t.conflictTitle}
      onClose={onCancel}
      dismissible={!busy}
      footer={
        <>
          <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button variant="danger" size="md" disabled={busy} onClick={onForce}>
            {busy && <Spinner className="h-3 w-3" />}
            {t.forceOverwrite}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0">{t.conflictBody}</p>
        <div className="scroll-thin flex max-h-56 flex-col gap-2 overflow-y-auto">
          {conflicts.map((conflict) => (
            <div
              key={conflict.rel_path}
              className="rounded-md border border-line bg-panel px-3 py-2.5"
            >
              <div className="break-all font-mono text-xs font-semibold [overflow-wrap:anywhere]">
                {conflict.rel_path}
              </div>
              <div className="mt-0.5 text-xs text-muted">{reason}</div>
            </div>
          ))}
        </div>
      </div>
    </Modal>
  );
}

export function ActiveWarningDialog({
  lastActivityMs,
  busy,
  onWait,
  onContinue,
}: {
  lastActivityMs: number;
  busy: boolean;
  onWait: () => void;
  onContinue: () => void;
}) {
  const t = useT();
  const ago = formatActivityAgo(lastActivityMs, Date.now(), t);

  return (
    <Modal
      title={t.activeTitle}
      onClose={onWait}
      dismissible={!busy}
      footer={
        <>
          <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onWait}>
            {t.activeWait}
          </Button>
          <Button variant="primary" size="md" disabled={busy} onClick={onContinue}>
            {busy && <Spinner className="h-3 w-3" />}
            {t.activeContinue}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0">{t.activeBody}</p>
        <p className="m-0 text-muted">{t.activeLastActivity(ago)}</p>
      </div>
    </Modal>
  );
}

export function BranchMismatchDialog({
  snapshotBranch,
  currentBranch,
  canSwitch,
  gitStatus,
  busy,
  onCancel,
  onFileOnly,
  onSwitchToBranch,
}: {
  snapshotBranch: string;
  currentBranch: string | null;
  canSwitch: boolean;
  gitStatus: GitStatus | null;
  busy: boolean;
  onCancel: () => void;
  onFileOnly: () => void;
  onSwitchToBranch: () => void;
}) {
  const t = useT();
  const offerSwitch =
    canSwitch && gitStatus?.is_repo !== false && gitStatus?.can_manage !== false;

  let noSwitchReason = t.branchMismatchNoSwitchGeneric;
  if (gitStatus && gitStatus.is_repo && !gitStatus.can_manage) {
    noSwitchReason = t.branchMismatchNoSwitch(gitStatus.repo_root ?? "");
  } else if (
    gitStatus &&
    gitStatus.is_repo &&
    gitStatus.branches.length > 0 &&
    !gitStatus.branches.some((branch) => branch.name === snapshotBranch)
  ) {
    noSwitchReason = t.branchMismatchBranchGone(snapshotBranch);
  }

  return (
    <Modal
      title={t.branchMismatchTitle}
      onClose={onCancel}
      dismissible={!busy}
      footer={
        <>
          <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onCancel}>
            {t.cancel}
          </Button>
          <Button
            variant={offerSwitch ? "secondary" : "primary"}
            size="md"
            disabled={busy}
            onClick={onFileOnly}
          >
            {!offerSwitch && busy && <Spinner className="h-3 w-3" />}
            {t.branchMismatchFileOnly}
          </Button>
          {offerSwitch && (
            <Button variant="primary" size="md" disabled={busy} onClick={onSwitchToBranch}>
              {busy && <Spinner className="h-3 w-3" />}
              {t.branchMismatchSwitch(snapshotBranch)}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0">
          {t.branchMismatchBody(snapshotBranch, currentBranch ?? t.branchMismatchNoBranch)}
        </p>
        <div className="flex flex-col gap-1 rounded-md border border-line bg-panel px-3 py-2.5">
          <div className="text-sm font-semibold">{t.branchMismatchFileOnly}</div>
          <p className="m-0 text-xs leading-5 text-muted">{t.branchMismatchFileOnlyHint}</p>
        </div>
        {offerSwitch ? (
          <div className="flex flex-col gap-1 rounded-md border border-line bg-panel px-3 py-2.5">
            <div className="text-sm font-semibold">{t.branchMismatchSwitch(snapshotBranch)}</div>
            <p className="m-0 text-xs leading-5 text-muted">
              {t.branchMismatchSwitchHint(snapshotBranch)}
            </p>
          </div>
        ) : (
          <p className="m-0 rounded-md border border-mod bg-panel px-3 py-2.5 text-xs leading-5 text-mod">
            {noSwitchReason}
          </p>
        )}
      </div>
    </Modal>
  );
}
