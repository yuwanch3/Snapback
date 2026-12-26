import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import type { BranchEvent, GitStatus } from "../types";
import { useT } from "../i18n";
import {
  branchEventKindLabel,
  branchEventSummary,
  branchSourceLabel,
  formatClock,
  formatDayLabel,
  localDateKey,
  shortHead,
} from "../format";
import { IconCheck, IconTrash } from "./icons";
import { Button, Modal, Spinner, cx } from "./ui";

type BranchTab = "branches" | "events";

export function BranchDialog({
  projectName,
  status,
  events,
  busy,
  nowMs,
  onClose,
  onCreate,
  onSwitch,
  onDelete,
}: {
  projectName: string;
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
  const [adding, setAdding] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);

  const inputRef = useRef<HTMLInputElement>(null);
  const newBranchRef = useRef<HTMLButtonElement>(null);
  const cancelDeleteRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const trashRefs = useRef(new Map<string, HTMLButtonElement>());

  const working = busy || pending !== null;
  const editable = Boolean(status?.is_repo && status.can_manage);

  useEffect(() => {
    if (adding) inputRef.current?.focus();
  }, [adding]);

  useEffect(() => {
    if (confirmDelete) cancelDeleteRef.current?.focus();
  }, [confirmDelete]);

  const dayGroups = useMemo(() => {
    const groups: Array<{ key: string; label: string; events: BranchEvent[] }> = [];
    for (const event of events) {
      const key = localDateKey(event.created_at);
      const last = groups[groups.length - 1];
      if (last && last.key === key) {
        last.events.push(event);
      } else {
        groups.push({
          key,
          label: formatDayLabel(event.created_at, nowMs, t),
          events: [event],
        });
      }
    }
    return groups;
  }, [events, nowMs, t]);

  const openForm = () => {
    if (working) return;
    setConfirmDelete(null);
    setActionError(null);
    setFormError(null);
    setName("");
    setSwitchNow(true);
    setAdding(true);
  };

  const closeForm = () => {
    if (working) return;
    setAdding(false);
    setName("");
    setFormError(null);
    setSwitchNow(true);
    window.requestAnimationFrame(() => newBranchRef.current?.focus());
  };

  const submitCreate = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed || working) return;
    setFormError(null);
    setActionError(null);
    setPending("create");
    try {
      const err = await onCreate(trimmed, switchNow);
      if (err) {
        setFormError(err);
      } else {
        setAdding(false);
        setName("");
        setSwitchNow(true);
        setFormError(null);
        window.requestAnimationFrame(() => newBranchRef.current?.focus());
      }
    } finally {
      setPending(null);
    }
  };

  const focusInsideDialog = () => {
    const dialog = closeRef.current?.closest<HTMLElement>('[role="dialog"]');
    const active = document.activeElement;
    return Boolean(dialog && active && dialog.contains(active));
  };

  const afterPaint = (fn: () => void) => {
    window.requestAnimationFrame(() => window.requestAnimationFrame(fn));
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
      // The Switch button unmounts when its row becomes current; move focus
      // back into the dialog so Escape and the focus trap keep working.
      afterPaint(() => {
        if (focusInsideDialog()) return;
        const target = newBranchRef.current?.isConnected
          ? newBranchRef.current
          : closeRef.current;
        target?.focus();
      });
    }
  };

  const cancelDelete = () => {
    const targetName = confirmDelete;
    setConfirmDelete(null);
    if (!targetName) return;
    window.requestAnimationFrame(() => trashRefs.current.get(targetName)?.focus());
  };

  const confirmRemove = async (branch: string) => {
    if (working) return;
    setActionError(null);
    setPending(`delete:${branch}`);
    try {
      const err = await onDelete(branch);
      if (err) setActionError(err);
      setConfirmDelete(null);
      afterPaint(() => {
        const trash = trashRefs.current.get(branch);
        const target = trash?.isConnected
          ? trash
          : newBranchRef.current?.isConnected
            ? newBranchRef.current
            : closeRef.current;
        target?.focus();
      });
    } finally {
      setPending(null);
    }
  };

  const onFormKeyDown = (event: ReactKeyboardEvent<HTMLFormElement>) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    closeForm();
  };

  const onTabKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (
      event.key !== "ArrowLeft" &&
      event.key !== "ArrowRight" &&
      event.key !== "Home" &&
      event.key !== "End"
    ) {
      return;
    }
    const tabs = Array.from(
      event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]'),
    );
    if (tabs.length === 0) return;
    const current = tabs.indexOf(document.activeElement as HTMLButtonElement);
    let next = current < 0 ? 0 : current;
    if (event.key === "ArrowRight") next = (next + 1) % tabs.length;
    else if (event.key === "ArrowLeft") next = (next - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    event.preventDefault();
    setTab(next === 0 ? "branches" : "events");
    tabs[next]?.focus();
  };

  const closeButton = (
    <Button
      ref={closeRef}
      variant="secondary"
      size="md"
      data-autofocus
      disabled={working}
      onClick={onClose}
    >
      {t.close}
    </Button>
  );

  const footer = status?.is_repo ? (
    <div className="flex w-full items-center justify-between gap-4">
      <div className="min-w-0 flex-1">
        {tab === "branches" ? (
          editable && !adding ? (
            <Button
              ref={newBranchRef}
              variant="secondary"
              size="md"
              disabled={working}
              onClick={openForm}
            >
              + {t.branchCreateLabel}
            </Button>
          ) : null
        ) : (
          <span className="text-muted">{t.branchEventsHint}</span>
        )}
      </div>
      {closeButton}
    </div>
  ) : (
    closeButton
  );

  return (
    <Modal
      title={t.branchTitle}
      subtitle={projectName}
      onClose={onClose}
      dismissible={!working}
      headerClassName="px-5 py-3 pr-3"
      scrollable={false}
      bodyClassName="flex flex-col"
      footer={footer}
    >
      {!status ? (
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
          <p className="m-0 text-muted">{t.branchLoadFailed}</p>
        </div>
      ) : !status.is_repo ? (
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-5 py-4">
          <p className="m-0 text-muted">{t.branchNotRepo}</p>
        </div>
      ) : (
        <>
          <div
            role="tablist"
            aria-label={t.branchTitle}
            onKeyDown={onTabKeyDown}
            className="flex flex-none gap-5 border-b border-line px-5"
          >
            <button
              type="button"
              role="tab"
              aria-selected={tab === "branches"}
              onClick={() => setTab("branches")}
              className={cx(
                "focus-inset h-[34px] border-b-2 font-semibold transition-colors",
                tab === "branches"
                  ? "border-accent text-fg"
                  : "border-transparent text-muted hover:text-fg",
              )}
            >
              {t.branchList} {status.branches.length}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "events"}
              onClick={() => setTab("events")}
              className={cx(
                "focus-inset h-[34px] border-b-2 font-semibold transition-colors",
                tab === "events"
                  ? "border-accent text-fg"
                  : "border-transparent text-muted hover:text-fg",
              )}
            >
              {t.branchEventsTab}
            </button>
          </div>

          {tab === "branches" ? (
            <div
              role="tabpanel"
              aria-label={t.branchList}
              className="scroll-thin min-h-0 flex-1 overflow-y-auto"
            >
              {status.dirty && (
                <div className="border-b border-line px-5 py-2.5 text-mod">
                  {t.branchDirtyHint}
                </div>
              )}

              {!status.can_manage && (
                <p className="m-0 border-b border-line px-5 py-2.5 text-muted">
                  {t.branchSubfolder(status.repo_root ?? "")}
                </p>
              )}

              {status.detached && (
                <div
                  className="flex h-11 items-center border-b border-line px-5"
                  title={status.head ?? undefined}
                >
                  <span className="truncate font-mono text-xs">
                    {t.branchDetachedShort(shortHead(status.head))}
                  </span>
                </div>
              )}

              {actionError && (
                <div
                  role="alert"
                  className="border-b border-line px-5 py-2.5 text-del [overflow-wrap:anywhere]"
                >
                  {actionError}
                </div>
              )}

              {status.branches.length === 0 ? (
                <p className="m-0 px-5 py-3 text-muted">{t.branchEmpty}</p>
              ) : (
                status.branches.map((branch) => {
                  if (confirmDelete === branch.name) {
                    const deleting = pending === `delete:${branch.name}`;
                    return (
                      <div
                        key={branch.name}
                        className="flex flex-col gap-2 border-b border-line bg-del-bg pb-3 pl-[46px] pr-5 pt-2.5"
                      >
                        <div>
                          <div className="font-semibold">
                            {t.branchDeleteConfirmTitle(branch.name)}
                          </div>
                          <div className="text-muted">{t.branchDeleteConfirmBody}</div>
                        </div>
                        <div className="flex justify-end gap-2">
                          <Button
                            ref={cancelDeleteRef}
                            variant="secondary"
                            size="xs"
                            disabled={working}
                            onClick={cancelDelete}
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
                    );
                  }

                  const switching = pending === `switch:${branch.name}`;
                  return (
                    <div
                      key={branch.name}
                      className="flex h-11 items-center gap-2.5 border-b border-line px-5"
                    >
                      <span className="flex w-4 flex-none items-center justify-center">
                        {branch.is_current && (
                          <span role="img" aria-label={t.branchCurrentMark} className="flex">
                            <IconCheck className="h-4 w-4 text-accent" />
                          </span>
                        )}
                      </span>
                      <span
                        className={cx(
                          "min-w-0 flex-1 truncate font-mono text-xs",
                          branch.is_current && "font-semibold",
                        )}
                        title={branch.name}
                      >
                        {branch.name}
                      </span>
                      {branch.head && (
                        <span
                          className="flex-none font-mono text-xs text-muted"
                          title={branch.head}
                        >
                          {shortHead(branch.head)}
                        </span>
                      )}
                      <span className="flex w-[110px] flex-none items-center justify-end gap-1.5">
                        {editable && !branch.is_current && (
                          <>
                            <Button
                              variant="secondary"
                              size="xs"
                              disabled={working}
                              aria-label={switching ? t.branchSwitching : undefined}
                              title={switching ? t.branchSwitching : undefined}
                              onClick={() => void switchTo(branch.name)}
                            >
                              {switching ? <Spinner className="h-3 w-3" /> : t.branchSwitch}
                            </Button>
                            <button
                              ref={(node) => {
                                if (node) trashRefs.current.set(branch.name, node);
                                else trashRefs.current.delete(branch.name);
                              }}
                              type="button"
                              aria-label={t.branchDelete}
                              title={t.branchDelete}
                              disabled={working}
                              onClick={() => {
                                setActionError(null);
                                setConfirmDelete(branch.name);
                              }}
                              className="focus-inset flex h-[30px] w-[30px] flex-none items-center justify-center rounded-md border-0 bg-transparent text-muted transition-colors hover:text-del focus-visible:text-del disabled:cursor-not-allowed disabled:opacity-50"
                            >
                              <IconTrash className="h-4 w-4" />
                            </button>
                          </>
                        )}
                      </span>
                    </div>
                  );
                })
              )}

              {adding && editable && (
                <form
                  onSubmit={(event) => void submitCreate(event)}
                  onKeyDown={onFormKeyDown}
                  className="flex flex-col gap-2 px-5 py-3"
                >
                  <div className="flex gap-2">
                    <input
                      ref={inputRef}
                      type="text"
                      value={name}
                      disabled={working}
                      onChange={(event) => setName(event.target.value)}
                      placeholder={t.branchCreatePlaceholder}
                      aria-label={t.branchCreateLabel}
                      spellCheck={false}
                      autoComplete="off"
                      className="h-8 min-w-0 flex-1 rounded-md border border-line2 bg-bg px-2.5 font-mono text-xs text-fg disabled:opacity-50"
                    />
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={working}
                      onClick={closeForm}
                    >
                      {t.cancel}
                    </Button>
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      className="px-4"
                      disabled={working || name.trim().length === 0}
                    >
                      {pending === "create" && <Spinner className="h-3 w-3" />}
                      {pending === "create" ? t.branchCreating : t.branchCreate}
                    </Button>
                  </div>
                  <label className="flex items-center gap-2 text-muted">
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
                    <div role="alert" className="text-del [overflow-wrap:anywhere]">
                      {formError}
                    </div>
                  )}
                </form>
              )}
            </div>
          ) : (
            <div
              role="tabpanel"
              aria-label={t.branchEventsTab}
              className="scroll-thin min-h-0 flex-1 overflow-y-auto pb-2"
            >
              {events.length === 0 ? (
                <p className="m-0 px-5 py-3 text-muted">{t.branchEventsEmpty}</p>
              ) : (
                dayGroups.map((group) => (
                  <div key={group.key}>
                    <div className="px-5 pb-1 pt-3 text-xs font-semibold text-muted">
                      {group.label}
                    </div>
                    {group.events.map((event) => {
                      const content = branchEventSummary(event, t);
                      return (
                        <div
                          key={event.id}
                          className="flex h-[34px] items-center gap-3 px-5"
                        >
                          <span className="w-[38px] flex-none tabular-nums text-muted">
                            {formatClock(event.created_at)}
                          </span>
                          <span className="w-[52px] flex-none text-muted">
                            {branchEventKindLabel(event.kind, t)}
                          </span>
                          <span
                            className="min-w-0 flex-1 truncate font-mono text-xs"
                            title={content}
                          >
                            {content}
                          </span>
                          <span
                            className={cx(
                              "flex-none whitespace-nowrap",
                              event.source === "git" ? "text-fg" : "text-muted",
                            )}
                          >
                            {branchSourceLabel(event.source, t)}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                ))
              )}
            </div>
          )}
        </>
      )}
    </Modal>
  );
}
