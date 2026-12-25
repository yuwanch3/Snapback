import { useCallback, useEffect, useRef, useState } from "react";
import type { GitStatus, ProjectInfo } from "../types";
import { useT } from "../i18n";
import { shortHead } from "../format";
import {
  IconBranch,
  IconCheck,
  IconChevronDown,
  IconFolder,
  IconPlus,
  IconRefresh,
  Logo,
} from "./icons";
import { Button, Spinner, cx } from "./ui";

export function Toolbar({
  projects,
  removedProjects,
  activeProject,
  branchStatus,
  busy,
  onChooseProject,
  onPickFolder,
  onStopWatching,
  onResumeWatch,
  onRefreshWatch,
  onToggleWatchHidden,
  onCheckpoint,
  onOpenBranches,
  onOpenMcp,
  onOpenSettings,
  onRemoveProject,
  onRestoreProject,
}: {
  projects: ProjectInfo[];
  removedProjects: ProjectInfo[];
  activeProject: ProjectInfo | null;
  branchStatus: GitStatus | null;
  busy: string | null;
  onChooseProject: (id: string) => void;
  onPickFolder: () => void;
  onStopWatching: () => void;
  onResumeWatch: () => void;
  onRefreshWatch: () => void;
  onToggleWatchHidden: (enabled: boolean) => void;
  onCheckpoint: () => void;
  onOpenBranches: () => void;
  onOpenMcp: () => void;
  onOpenSettings: () => void;
  onRemoveProject: () => void;
  onRestoreProject: (project: ProjectInfo) => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const closeMenu = useCallback((focusTrigger: boolean) => {
    setOpen(false);
    if (focusTrigger) triggerRef.current?.focus();
  }, []);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      const root = rootRef.current;
      if (root && event.target instanceof Node && root.contains(event.target)) return;
      setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const menu = menuRef.current;
    if (!menu) return;
    const current =
      menu.querySelector<HTMLElement>('[role="menuitemradio"][aria-checked="true"]') ??
      menu.querySelector<HTMLElement>('[role="menuitem"]');
    current?.focus();
  }, [open]);

  const onTriggerKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === "ArrowDown" || event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      setOpen(true);
    } else if (event.key === "Escape" && open) {
      event.preventDefault();
      closeMenu(true);
    }
  };

  const onMenuKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const menu = menuRef.current;
    if (!menu) return;
    const items = Array.from(
      menu.querySelectorAll<HTMLElement>(
        '[role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"]',
      ),
    ).filter((el) => !el.hasAttribute("disabled"));
    if (items.length === 0) return;
    const index = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "ArrowDown") {
      event.preventDefault();
      items[(index + 1 + items.length) % items.length]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      items[(index - 1 + items.length) % items.length]?.focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      items[0]?.focus();
    } else if (event.key === "End") {
      event.preventDefault();
      items[items.length - 1]?.focus();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeMenu(true);
    } else if (event.key === "Tab") {
      closeMenu(false);
    }
  };

  const watched = Boolean(activeProject?.watched);
  const watchBusy = busy === "watch" || busy === "watch-refresh" || busy === "watch-hidden";

  return (
    <header className="flex h-14 flex-none items-stretch border-b border-line bg-panel">
      <div ref={rootRef} className="side-pane relative flex-none border-r border-line">
        <button
          ref={triggerRef}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={t.pickProject}
          title={activeProject?.root_path ?? t.pickProject}
          onClick={() => setOpen((value) => !value)}
          onKeyDown={onTriggerKeyDown}
          className="focus-inset flex h-full w-full items-center gap-2.5 px-3.5 text-left text-fg hover:bg-sel"
        >
          <Logo className="h-7 w-7 flex-none" />
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="truncate font-semibold leading-[18px]">
              {activeProject ? activeProject.name : t.noProject}
            </span>
            <span className="truncate text-2xs leading-4 text-muted">
              {activeProject ? activeProject.root_path : t.noProjectSub}
            </span>
          </span>
          <IconChevronDown className="h-3.5 w-3.5 flex-none text-muted" />
        </button>

        {open && (
          <div
            ref={menuRef}
            role="menu"
            aria-label={t.pickProject}
            onKeyDown={onMenuKeyDown}
            className="scroll-thin absolute left-0 top-[calc(100%+4px)] z-40 max-h-[70vh] w-[300px] max-w-[calc(100vw-16px)] overflow-y-auto rounded-md border border-line bg-bg py-1 text-fg"
          >
            {projects.length === 0 && (
              <div className="px-3 py-2 text-xs text-muted">{t.noProjectSub}</div>
            )}
            {projects.map((project) => {
              const active = project.id === activeProject?.id;
              return (
                <button
                  key={project.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={active}
                  onClick={() => {
                    closeMenu(true);
                    onChooseProject(project.id);
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px]"
                >
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-semibold leading-[18px]">{project.name}</span>
                    <span className="truncate text-2xs leading-4 text-muted">{project.root_path}</span>
                  </span>
                  {active && (
                    <IconCheck className="h-3.5 w-3.5 flex-none text-accent-text" />
                  )}
                  {active && <span className="sr-only">{t.activeProjectMark}</span>}
                </button>
              );
            })}
            <div className="my-1 border-t border-line" role="separator" />
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                closeMenu(true);
                onPickFolder();
              }}
              className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px]"
            >
              <IconFolder className="h-4 w-4 flex-none text-muted" />
              <span>{t.addFolder}</span>
            </button>
            {activeProject && (
              <>
                <button
                  type="button"
                  role="menuitem"
                  disabled={!watched || watchBusy}
                  onClick={() => {
                    closeMenu(true);
                    onStopWatching();
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <span className="flex h-4 w-4 flex-none items-center justify-center" aria-hidden="true">
                    <span className="h-2.5 w-2.5 rounded-[2px] bg-line2" />
                  </span>
                  <span>{t.stopWatching}</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy !== null}
                  title={t.refreshWatchTitle}
                  onClick={() => {
                    closeMenu(true);
                    onRefreshWatch();
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <IconRefresh className="h-4 w-4 flex-none text-muted" />
                  <span>{t.refreshWatch}</span>
                </button>
                <button
                  type="button"
                  role="menuitemcheckbox"
                  aria-checked={Boolean(activeProject.watch_hidden)}
                  aria-label={t.watchHidden}
                  title={t.watchHiddenTitle}
                  disabled={busy !== null}
                  onClick={() => {
                    closeMenu(true);
                    onToggleWatchHidden(!activeProject.watch_hidden);
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <span
                    className="flex h-4 w-4 flex-none items-center justify-center"
                    aria-hidden="true"
                  >
                    {activeProject.watch_hidden && (
                      <IconCheck className="h-3.5 w-3.5 text-accent-text" />
                    )}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{t.watchHidden}</span>
                  {activeProject.watch_hidden && (
                    <span className="sr-only">{t.watchHiddenOnMark}</span>
                  )}
                </button>
                <div className="my-1 border-t border-line" role="separator" />
                <button
                  type="button"
                  role="menuitem"
                  disabled={busy !== null}
                  onClick={() => {
                    closeMenu(true);
                    onRemoveProject();
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left text-del hover:bg-del-bg focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <span className="flex h-4 w-4 flex-none items-center justify-center" aria-hidden="true">
                    <span className="h-2.5 w-2.5 rounded-[2px] bg-current" />
                  </span>
                  <span>{t.projectRemoveMenu}</span>
                </button>
              </>
            )}
            {removedProjects.length > 0 && (
              <>
                <div className="my-1 border-t border-line" role="separator" />
                <div className="px-3 pb-1 pt-1.5 text-2xs font-semibold uppercase tracking-wide text-muted">
                  {t.projectRemovedSection}
                </div>
                {removedProjects.map((project) => {
                  const restoring = busy === `project-restore:${project.id}`;
                  return (
                    <button
                      key={project.id}
                      type="button"
                      role="menuitem"
                      disabled={busy !== null}
                      title={t.projectRestoreTitle(project.name)}
                      onClick={() => {
                        closeMenu(true);
                        onRestoreProject(project);
                      }}
                      className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-sel focus-visible:outline-offset-[-2px] disabled:cursor-not-allowed disabled:opacity-50"
                    >
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="truncate font-semibold leading-[18px]">{project.name}</span>
                        <span className="truncate text-2xs leading-4 text-muted">
                          {project.root_path}
                        </span>
                      </span>
                      <span className="flex flex-none items-center gap-1.5 text-2xs font-semibold text-accent-text">
                        {restoring && <Spinner className="h-3 w-3" />}
                        {restoring ? t.projectRestoring : t.projectRestore}
                      </span>
                    </button>
                  );
                })}
              </>
            )}
          </div>
        )}
      </div>

      <div className="flex min-w-0 flex-1 items-center gap-2 px-3.5">
        <button
          type="button"
          onClick={() => (watched ? onStopWatching() : onResumeWatch())}
          disabled={!activeProject || watchBusy}
          title={watched ? t.watchPauseTitle : t.watchResumeTitle}
          aria-pressed={watched}
          className={cx(
            "inline-flex h-8 flex-none items-center gap-2 whitespace-nowrap rounded-md border border-line bg-bg px-3 text-fg hover:bg-panel disabled:cursor-not-allowed disabled:opacity-50",
          )}
        >
          {watchBusy ? (
            <Spinner className="h-2.5 w-2.5" />
          ) : (
            <span
              aria-hidden="true"
              className={cx("h-2 w-2 flex-none rounded-full", watched ? "bg-add" : "bg-line2")}
            />
          )}
          {watched ? t.watching : t.paused}
        </button>
        <button
          type="button"
          onClick={onRefreshWatch}
          disabled={!activeProject || busy !== null}
          title={t.refreshWatchTitle}
          aria-label={t.refreshWatch}
          className="inline-flex h-8 w-8 flex-none items-center justify-center rounded-md border border-line bg-bg text-fg hover:bg-panel disabled:cursor-not-allowed disabled:opacity-50"
        >
          {busy === "watch-refresh" ? (
            <Spinner className="h-3 w-3" />
          ) : (
            <IconRefresh className="h-3.5 w-3.5" />
          )}
        </button>
        {activeProject && branchStatus?.is_repo && (
          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenBranches}
            title={t.branchButtonTitle}
          >
            <IconBranch className="h-3.5 w-3.5 flex-none" />
            <span className="max-w-[160px] truncate font-mono">
              {branchStatus.detached
                ? t.branchDetachedShort(shortHead(branchStatus.head))
                : (branchStatus.current_branch ?? t.branch)}
            </span>
          </Button>
        )}
        <span className="flex-1" />
        <Button
          variant="secondary"
          size="sm"
          onClick={onCheckpoint}
          disabled={!activeProject || busy === "checkpoint"}
          title={t.checkpointTitle}
        >
          {busy === "checkpoint" ? <Spinner className="h-3 w-3" /> : <IconPlus className="h-3.5 w-3.5" />}
          {t.checkpoint}
        </Button>
        <Button variant="ghost" size="sm" onClick={onOpenMcp}>
          {t.connect}
        </Button>
        <Button variant="ghost" size="sm" onClick={onOpenSettings}>
          {t.settings}
        </Button>
      </div>
    </header>
  );
}
