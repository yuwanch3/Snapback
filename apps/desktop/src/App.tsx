import { I18nProvider, useT, type Lang } from "./i18n";
import { useTheme, type ThemePref } from "./hooks/useTheme";
import { useLanguage } from "./hooks/useLanguage";
import { useSnapback } from "./hooks/useSnapback";
import { Toolbar } from "./components/Toolbar";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { DetailPane } from "./components/DetailPane";
import { RenameDialog } from "./components/RenameDialog";
import { RestoreResultDialog } from "./components/RestoreResultDialog";
import { ActiveWarningDialog, ConflictDialog } from "./components/WarningDialogs";
import { SettingsDialog } from "./components/SettingsDialog";
import { McpDialog } from "./components/McpDialog";
import {
  DragOverlay,
  FatalView,
  LoadingView,
  NoProjectView,
  NoSnapshotsView,
} from "./components/EmptyStates";
import { Button, Spinner, ToastHost } from "./components/ui";
import { rememberTrigger } from "./focus-return";

export default function App() {
  const { theme, setTheme } = useTheme();
  const { lang, setLang } = useLanguage();
  return (
    <I18nProvider lang={lang} setLang={setLang}>
      <Shell
        theme={theme}
        onThemeChange={setTheme}
        lang={lang}
        onLangChange={setLang}
      />
    </I18nProvider>
  );
}

function Shell({
  theme,
  onThemeChange,
  lang,
  onLangChange,
}: {
  theme: ThemePref;
  onThemeChange: (theme: ThemePref) => void;
  lang: Lang;
  onLangChange: (lang: Lang) => void;
}) {
  const t = useT();
  const s = useSnapback(t, lang);
  const activeProject = s.activeProject;

  let body: React.ReactNode;
  if (s.fatal) {
    body = <FatalView message={s.fatal} />;
  } else if (!s.boot) {
    body = (
      <div className="flex min-h-0 flex-1 items-center justify-center gap-2 p-8 text-muted">
        <Spinner />
        {t.booting}
      </div>
    );
  } else if (!activeProject) {
    body = <NoProjectView busy={s.busy === "add"} onPickFolder={() => void s.pickFolder()} />;
  } else {
    const selected = s.selectedSnapshot;
    let content: React.ReactNode;
    if (s.loading && s.snapshots.length === 0) {
      content = <LoadingView name={activeProject.name} />;
    } else if (s.snapshots.length === 0) {
      content = (
        <NoSnapshotsView
          watched={activeProject.watched}
          busy={s.busy}
          onCheckpoint={() => void s.handleCheckpoint()}
          onResumeWatch={() => void s.resumeWatch()}
        />
      );
    } else if (!selected) {
      content = (
        <main className="flex min-h-0 flex-1 items-center justify-center p-8">
          <div className="flex w-full max-w-[420px] flex-col items-center gap-3 text-center">
            <h1 className="m-0 text-xl font-semibold leading-6">{t.savedEmptyTitle}</h1>
            <p className="m-0 text-muted">{t.savedEmptyBody}</p>
            <Button variant="secondary" size="sm" onClick={() => s.setFilter("all")}>
              {t.showAll}
            </Button>
          </div>
        </main>
      );
    } else {
      content = (
        <DetailPane
          key={`${activeProject.id}:${selected.id}`}
          snapshot={selected}
          rootPath={activeProject.root_path}
          runs={s.runs}
          busy={s.busy}
          restoring={s.restoring}
          nowMs={s.nowMs}
          detailTab={s.detailTab}
          onTabChange={s.setDetailTab}
          onTogglePinned={(snapshot) => void s.handleTogglePinned(snapshot)}
          onOpenRename={s.openRename}
          onRequestFullRestore={s.requestFullRestore}
          onRequestFilesRestore={s.requestFilesRestore}
          onUndoRun={s.requestUndoRun}
        />
      );
    }

    body = (
      <div className="flex min-h-0 flex-1">
        <Sidebar
          visibleSnapshots={s.visibleSnapshots}
          filter={s.filter}
          selectedId={selected?.id ?? null}
          nowMs={s.nowMs}
          onFilter={s.setFilter}
          onSelect={s.handleSelect}
        />
        {content}
      </div>
    );
  }

  return (
    <div
      className="relative flex h-full flex-col overflow-hidden bg-bg text-fg"
      onClickCapture={(event) => rememberTrigger(event.target)}
    >
      <Toolbar
        projects={s.projects}
        activeProject={activeProject}
        busy={s.busy}
        onChooseProject={s.chooseProject}
        onPickFolder={() => void s.pickFolder()}
        onStopWatching={() => void s.stopWatching()}
        onResumeWatch={() => void s.resumeWatch()}
        onCheckpoint={() => void s.handleCheckpoint()}
        onOpenMcp={s.openMcp}
        onOpenSettings={s.openSettings}
      />

      {body}

      <StatusBar version={s.boot?.version ?? "0.3.0"} />

      <ToastHost toasts={s.toasts} onDismiss={s.dismissToast} />

      {s.dragging && <DragOverlay />}

      {s.settingsOpen && (
        <SettingsDialog
          dataDir={s.boot?.data_dir ?? ""}
          autostart={s.boot?.autostart_enabled ?? false}
          theme={theme}
          onThemeChange={onThemeChange}
          lang={lang}
          onLangChange={onLangChange}
          onClose={s.closeSettings}
          onAutostartChange={s.handleAutostartChange}
          onOpenDataDir={s.handleOpenDataDir}
          onGc={s.handleGc}
        />
      )}

      {s.mcpOpen && <McpDialog onClose={s.closeMcp} />}

      {s.renameTarget && (
        <RenameDialog
          key={s.renameTarget.id}
          snapshot={s.renameTarget}
          saving={s.busy === "label"}
          onSave={(label) => {
            if (s.renameTarget) void s.handleSaveLabel(s.renameTarget, label);
          }}
          onCancel={s.cancelRename}
        />
      )}

      {s.result && (
        <RestoreResultDialog
          result={s.result}
          onClose={() => {
            s.closeResult();
            // The restored snapshot becomes the new selection, so the
            // original trigger is replaced. On the files tab, focus its
            // replacement; on the sessions tab, keep focus on the tab.
            window.requestAnimationFrame(() => {
              const tab = document.querySelector<HTMLElement>(
                'main [role="tab"][aria-selected="true"]',
              );
              const target =
                s.detailTab === "runs"
                  ? tab
                  : document.querySelector<HTMLElement>("[data-restore-trigger]") ?? tab;
              target?.focus();
            });
          }}
        />
      )}

      {s.conflict && (
        <ConflictDialog
          conflicts={s.conflict.conflicts}
          actor={s.conflict.pending.actor}
          busy={s.restoring}
          onCancel={s.cancelConflict}
          onForce={s.forceRestore}
        />
      )}

      {s.activeWarn && (
        <ActiveWarningDialog
          lastActivityMs={s.activeWarn.lastActivityMs}
          busy={s.restoring}
          onWait={s.cancelActiveWarn}
          onContinue={s.continueActive}
        />
      )}
    </div>
  );
}
