import { useState, type FormEvent } from "react";
import type { BranchEvent, GitStatus } from "../types";
import { useT } from "../i18n";
import {
  branchEventKindLabel,
  branchEventSummary,
  branchSourceLabel,
  formatClock,
  formatDayLabel,
  relativeTime,
  shortHead,
} from "../format";
import { Button, Modal, Spinner, cx } from "./ui";

type BranchTab = "branches" | "events";

export function BranchDialog({
  status,
  events,
  busy,
  nowMs,
  onClose,
  onCreate,
  onSwitch,
  onDelete,
}: {
  status: GitStatus | null;
  events: BranchEvent[];
  busy: boolean;
  nowMs: number;
  onClose: () => void;
  onCreate: (name: string, switchTo: boolean) => Promise<string | null>;
  onSwitch: (name: string) => Promise<string | null>;
  onDelete: (name: string) => Promise<string | null>;
}) {
  const t = useT();
  const [tab, setTab] = useState<BranchTab>("branches");
  const [name, setName] = useState("");
  const [switchNow, setSwitchNow] = useState(true);
  const [formError, setFormError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);

  const working = busy || pending !== null;
  const editable = Boolean(status?.is_repo && status.can_manage);

  const submitCreate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed || working) return;
    setFormError(null);
    setActionError(null);
    setPending("create");
    try {
      const err = await onCreate(trimmed, switchNow);
      if (err) setFormError(err);
      else setName("");
    } finally {
      setPending(null);
    }
  };

  const switchTo = async (branch: string) => {
    if (working) return;
    setActionError(null);
    setConfirmDelete(null);
    setPending(`switch:${branch}`);
    try {
      const err = await onSwitch(branch);
      if (err) setActionError(err);
    } finally {
      setPending(null);
    }
  };

  const confirmRemove = async (branch: string) => {
    if (working) return;
    setActionError(null);
    setPending(`delete:${branch}`);
    try {
      const err = await onDelete(branch);
      if (err) setActionError(err);
      setConfirmDelete(null);
    } finally {
      setPending(null);
    }
  };

  const currentText = status
    ? status.detached
      ? t.branchDetachedShort(shortHead(status.head))
      : (status.current_branch ?? "—")
    : "—";

  return (
    <Modal
      title={t.branchTitle}
      onClose={onClose}
      dismissible={!busy}
      footer={
        <Button variant="secondary" size="md" data-autofocus disabled={busy} onClick={onClose}>
          {t.close}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        {!status ? (
          <p className="m-0 text-sm text-muted">{t.branchLoadFailed}</p>
        ) : !status.is_repo ? (
          <p className="m-0 text-sm text-muted">{t.branchNotRepo}</p>
        ) : (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-line bg-panel px-3 py-2.5">
              <div className="min-w-0">
                <div className="text-2xs font-semibold uppercase tracking-wide text-muted">
                  {t.branchCurrent}
                </div>
                <div className="truncate font-mono text-sm font-semibold">{currentText}</div>
              </div>
              {status.head && (
                <span className="flex-none font-mono text-xs text-muted" title={status.head}>
                  {shortHead(status.head)}
                </span>
              )}
            </div>

            {!status.can_manage && (
              <p className="m-0 rounded-md border border-line bg-panel px-3 py-2.5 text-xs leading-5 text-muted">
                {t.branchSubfolder(status.repo_root ?? "")}
              </p>
            )}

            {status.dirty && status.can_manage && (
              <p className="m-0 rounded-md border border-mod bg-panel px-3 py-2.5 text-xs leading-5 text-mod">
                {t.branchDirtyHint}
              </p>
            )}

            <div
              role="tablist"
              aria-label={t.branchTitle}
              className="flex flex-none gap-5 border-b border-line"
            >
              <button
                type="button"
                role="tab"
                aria-selected={tab === "branches"}
                onClick={() => setTab("branches")}
                className={cx(
                  "focus-inset h-9 border-b-2 font-semibold transition-colors",
                  tab === "branches"
                    ? "border-accent text-fg"
                    : "border-transparent text-muted hover:text-fg",
                )}
              >
                {t.branchList} ({status.branches.length})
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={tab === "events"}
                onClick={() => setTab("events")}
                className={cx(
                  "focus-inset h-9 border-b-2 font-semibold transition-colors",
                  tab === "events"
                    ? "border-accent text-fg"
                    : "border-transparent text-muted hover:text-fg",
                )}
              >
                {t.branchEventsTab} ({events.length})
              </button>
            </div>

            {tab === "branches" ? (
              <div role="tabpanel" className="flex flex-col gap-3">
                {actionError && (
                  <div
                    role="alert"
                    className="rounded-md border border-del bg-del-bg px-3 py-2 text-xs leading-5 text-del [overflow-wrap:anywhere]"
                  >
                    {actionError}
                  </div>
                )}

                {editable && (
                  <form
                    onSubmit={(event) => void submitCreate(event)}
                    className="flex flex-col gap-2 rounded-md border border-line bg-panel px-3 py-3"
                  >
                    <label className="flex flex-col gap-1.5 text-xs font-semibold">
                      {t.branchCreateLabel}
                      <span className="flex gap-2">
                        <input
                          type="text"
                          value={name}
                          disabled={working}
                          onChange={(event) => setName(event.target.value)}
                          placeholder={t.branchCreatePlaceholder}
                          spellCheck={false}
                          autoComplete="off"
                          className="h-8 min-w-0 flex-1 rounded-md border border-line bg-bg px-2.5 font-mono text-sm font-normal text-fg disabled:opacity-50"
                        />
                        <Button
                          type="submit"
                          variant="primary"
                          size="sm"
                          disabled={working || name.trim().length === 0}
                        >
                          {pending === "create" && <Spinner className="h-3 w-3" />}
                          {pending === "create" ? t.branchCreating : t.branchCreate}
                        </Button>
                      </span>
                    </label>
                    <label className="flex items-center gap-2 text-xs font-normal text-muted">
                      <input
                        type="checkbox"
                        className="m-0 h-[14px] w-[14px] flex-none"
                        checked={switchNow}
                        disabled={working}
                        onChange={(event) => setSwitchNow(event.target.checked)}
                      />
                      {t.branchCreateSwitch}
                    </label>
                    {formError && (
                      <div role="alert" className="text-xs leading-5 text-del [overflow-wrap:anywhere]">
                        {formError}
                      </div>
                    )}
                  </form>
                )}

                {status.branches.length === 0 ? (
                  <p className="m-0 py-3 text-sm text-muted">{t.branchEmpty}</p>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    {status.branches.map((branch) => {
                      const deleting = pending === `delete:${branch.name}`;
                      const switching = pending === `switch:${branch.name}`;
                      const confirming = confirmDelete === branch.name;
                      return (
                        <div
                          key={branch.name}
                          className="flex flex-col gap-2 rounded-md border border-line bg-panel px-3 py-2"
                        >
                          <div className="flex items-center gap-2">
                            <span className="flex min-w-0 flex-1 flex-col">
                              <span className="flex min-w-0 items-center gap-2">
                                <span className="truncate font-mono text-sm font-semibold">
                                  {branch.name}
                                </span>
                                {branch.is_current && (
                                  <span className="flex-none rounded bg-add-bg px-1.5 py-0.5 text-2xs font-semibold text-add">
                                    {t.branchCurrentMark}
                                  </span>
                                )}
                              </span>
                              {branch.head && (
                                <span
                                  className="truncate font-mono text-2xs text-muted"
                                  title={branch.head}
                                >
                                  {shortHead(branch.head)}
                                </span>
                              )}
                            </span>
                            {editable && !branch.is_current && !confirming && (
                              <>
                                <Button
                                  variant="secondary"
                                  size="xs"
                                  disabled={working}
                                  onClick={() => void switchTo(branch.name)}
                                >
                                  {switching && <Spinner className="h-3 w-3" />}
                                  {switching ? t.branchSwitching : t.branchSwitch}
                                </Button>
                                <Button
                                  variant="danger"
                                  size="xs"
                                  disabled={working}
                                  onClick={() => {
                                    setActionError(null);
                                    setConfirmDelete(branch.name);
                                  }}
                                >
                                  {t.branchDelete}
                                </Button>
                              </>
                            )}
                          </div>
                          {confirming && (
                            <div className="flex flex-col gap-2 rounded-md border border-del bg-del-bg px-3 py-2.5">
                              <div className="text-sm font-semibold text-del">
                                {t.branchDeleteConfirmTitle(branch.name)}
                              </div>
                              <p className="m-0 text-xs leading-5 text-muted">
                                {t.branchDeleteConfirmBody}
                              </p>
                              <div className="flex justify-end gap-2">
                                <Button
                                  variant="secondary"
                                  size="xs"
                                  disabled={working}
                                  onClick={() => setConfirmDelete(null)}
                                >
                                  {t.cancel}
                                </Button>
                                <Button
                                  variant="danger"
                                  size="xs"
                                  disabled={working}
                                  onClick={() => void confirmRemove(branch.name)}
                                >
                                  {deleting && <Spinner className="h-3 w-3" />}
                                  {deleting ? t.branchDeleting : t.branchDeleteConfirm}
                                </Button>
                              </div>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            ) : (
              <div role="tabpanel" className="flex flex-col gap-2">
                <p className="m-0 text-xs text-muted">{t.branchEventsHint}</p>
                {events.length === 0 ? (
                  <p className="m-0 py-3 text-sm text-muted">{t.branchEventsEmpty}</p>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    {events.map((event) => (
                      <div
                        key={event.id}
                        className="flex items-start justify-between gap-3 rounded-md border border-line bg-panel px-3 py-2"
                      >
                        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                          <span className="text-sm font-semibold leading-5">
                            {branchEventSummary(event, t)}
                          </span>
                          <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-2xs text-muted">
                            <span>{branchEventKindLabel(event.kind, t)}</span>
                            <span aria-hidden="true">·</span>
                            <span>{branchSourceLabel(event.source, t)}</span>
                          </span>
                        </div>
                        <span
                          className="flex-none text-2xs text-muted"
                          title={`${formatDayLabel(event.created_at, nowMs, t)}, ${formatClock(event.created_at)}`}
                        >
                          {relativeTime(event.created_at, nowMs, t)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
