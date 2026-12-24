import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, onDaemonEvent, type RestoreArgs } from "../api";
import {
  errorText,
  formatClock,
  isSnapshotSaved,
  snapshotTitle,
} from "../format";
import type {
  Bootstrap,
  ConflictFile,
  GcResult,
  ProjectInfo,
  RestoreResult,
  RestoreScope,
  RunInfo,
  Snapshot,
} from "../types";
import type { Lang, T } from "../i18n";
import { useToasts } from "./useToasts";

export type DetailTab = "files" | "runs";
export type HistoryFilter = "all" | "saved";

export interface PendingRestore {
  args: RestoreArgs;
  kind: "full" | "files" | "run";
  actor?: string;
}

export interface ConflictState {
  conflicts: ConflictFile[];
  pending: PendingRestore;
}

export interface ActiveWarnState {
  lastActivityMs: number;
  pending: PendingRestore;
}

function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function readStoredProject(): string | null {
  try {
    return window.localStorage.getItem("snapback.lastProject");
  } catch {
    return null;
  }
}

function storeProject(id: string | null): void {
  try {
    if (id) window.localStorage.setItem("snapback.lastProject", id);
    else window.localStorage.removeItem("snapback.lastProject");
  } catch {
    // Storage may be unavailable; selection is simply not remembered.
  }
}

export function useSnapback(t: T, lang: Lang) {
  const tRef = useRef(t);
  tRef.current = t;

  const {
    toasts,
    pushToast: pushToastRaw,
    dismissToast,
    clearToasts,
  } = useToasts();

  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [fatal, setFatal] = useState<string | null>(null);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [snapshots, setSnapshots] = useState<Snapshot[]>([]);
  const [runs, setRuns] = useState<RunInfo[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [filter, setFilter] = useState<HistoryFilter>("all");
  const [detailTab, setDetailTab] = useState<DetailTab>("files");
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [dragging, setDragging] = useState(false);
  const [conflict, setConflict] = useState<ConflictState | null>(null);
  const [activeWarn, setActiveWarn] = useState<ActiveWarnState | null>(null);
  const [result, setResult] = useState<RestoreResult | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [mcpOpen, setMcpOpen] = useState(false);
  const [renameTarget, setRenameTarget] = useState<Snapshot | null>(null);

  const snapshotsRef = useRef<Snapshot[]>([]);
  const selectedIdRef = useRef<number | null>(null);
  const activeRootRef = useRef<string | null>(null);
  const projectIdRef = useRef<string | null>(null);
  const busyRef = useRef<string | null>(null);
  const activeProjectRef = useRef<ProjectInfo | null>(null);

  const startBusy = useCallback((label: string): boolean => {
    if (busyRef.current) return false;
    busyRef.current = label;
    setBusy(label);
    return true;
  }, []);

  const endBusy = useCallback(() => {
    busyRef.current = null;
    setBusy(null);
  }, []);

  const pushError = useCallback(
    (title: string, err: unknown) => {
      pushToastRaw("error", title, errorText(err));
    },
    [pushToastRaw],
  );

  const activeProject = useMemo(
    () => projects.find((project) => project.id === projectId) ?? null,
    [projects, projectId],
  );
  const activeRoot = activeProject?.root_path ?? null;

  activeRootRef.current = activeRoot;
  projectIdRef.current = projectId;
  activeProjectRef.current = activeProject;
  busyRef.current = busy;

  // Clear stale toasts when the interface language changes.
  const firstLang = useRef(lang);
  useEffect(() => {
    if (firstLang.current === lang) return;
    firstLang.current = lang;
    clearToasts();
  }, [lang, clearToasts]);

  /** Replace the snapshot list, deciding which snapshot stays selected. */
  const applySnapshots = useCallback((snaps: Snapshot[], mode: "latest" | "keep") => {
    const prevList = snapshotsRef.current;
    const prevSelected = selectedIdRef.current;
    const wasAtLatest =
      prevSelected != null && prevList.length > 0 && prevSelected === prevList[0]?.id;
    let next: number | null;
    if (snaps.length === 0) next = null;
    else if (
      mode === "keep" &&
      !wasAtLatest &&
      prevSelected != null &&
      snaps.some((snap) => snap.id === prevSelected)
    ) {
      next = prevSelected;
    } else next = snaps[0]?.id ?? null;
    snapshotsRef.current = snaps;
    selectedIdRef.current = next;
    setSnapshots(snaps);
    setSelectedId(next);
  }, []);

  const refreshProjectsQuiet = useCallback(async () => {
    try {
      setProjects(await api.listProjects());
    } catch {
      // Daemon may be restarting; the next event or tick retries.
    }
  }, []);

  const refreshActive = useCallback(
    async (mode: "latest" | "keep" = "keep", quiet = true) => {
      const root = activeRootRef.current;
      if (!root) return;
      try {
        const [snaps, runList] = await Promise.all([
          api.listSnapshots(root, 0),
          api.listRuns(root),
        ]);
        if (activeRootRef.current !== root) return;
        applySnapshots(snaps, mode);
        setRuns(runList);
      } catch (err) {
        if (!quiet) pushError(tRef.current.toastHistoryLoadFailed, err);
      }
    },
    [applySnapshots, pushError],
  );

  const chooseProject = useCallback((id: string | null) => {
    projectIdRef.current = id;
    setProjectId(id);
    storeProject(id);
  }, []);

  // Initial bootstrap: load projects and restore the last selected one.
  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const data = await api.bootstrap();
        if (!alive) return;
        setBoot(data);
        setProjects(data.projects);
        const stored = readStoredProject();
        const preferred = data.projects.find((p) => p.id === stored) ?? data.projects[0];
        if (preferred) {
          projectIdRef.current = preferred.id;
          setProjectId(preferred.id);
        }
      } catch (err) {
        if (alive) setFatal(errorText(err));
      }
    })();
    return () => {
      alive = false;
    };
  }, []);

  // Load snapshots + runs whenever the active project root changes.
  useEffect(() => {
    setDetailTab("files");
    setFilter("all");
    setConflict(null);
    setActiveWarn(null);
    setResult(null);
    setRenameTarget(null);

    if (!activeRoot) {
      snapshotsRef.current = [];
      selectedIdRef.current = null;
      setSnapshots([]);
      setSelectedId(null);
      setRuns([]);
      setLoading(false);
      return;
    }

    let cancelled = false;
    snapshotsRef.current = [];
    selectedIdRef.current = null;
    setSnapshots([]);
    setSelectedId(null);
    setRuns([]);
    setLoading(true);
    (async () => {
      try {
        const [snaps, runList] = await Promise.all([
          api.listSnapshots(activeRoot, 0),
          api.listRuns(activeRoot),
        ]);
        if (cancelled) return;
        applySnapshots(snaps, "latest");
        setRuns(runList);
      } catch (err) {
        if (!cancelled) pushError(tRef.current.toastHistoryLoadFailed, err);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeRoot, applySnapshots, pushError]);

  const addProjectByPath = useCallback(
    async (path: string) => {
      const trimmed = path.trim();
      if (!trimmed) return;
      if (!startBusy("add")) return;
      try {
        const info = await api.watchProject(trimmed);
        const list = await api.listProjects();
        setProjects(list);
        const tt = tRef.current;
        if (projectIdRef.current === info.id) {
          // Re-adding the already active project: just refresh its history.
          void refreshActive("keep", true);
          pushToastRaw("success", tt.toastWatching(info.name));
        } else {
          chooseProject(info.id);
          pushToastRaw("success", tt.toastWatching(info.name));
        }
        setNowMs(Date.now());
      } catch (err) {
        pushError(tRef.current.toastWatchFailed, err);
      } finally {
        endBusy();
      }
    },
    [chooseProject, endBusy, pushError, pushToastRaw, refreshActive, startBusy],
  );

  const pickFolder = useCallback(async () => {
    const tt = tRef.current;
    if (!isTauri()) {
      pushToastRaw("info", tt.pickerDesktopOnly);
      return;
    }
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({
        directory: true,
        multiple: false,
        title: tt.pickDialogTitle,
      });
      if (typeof selected === "string") void addProjectByPath(selected);
    } catch (err) {
      pushError(tRef.current.pickFolderFailed, err);
    }
  }, [addProjectByPath, pushError, pushToastRaw]);

  // Drag-and-drop a folder anywhere on the window to start watching it.
  useEffect(() => {
    if (!isTauri()) return;
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    (async () => {
      try {
        const { getCurrentWebview } = await import("@tauri-apps/api/webview");
        const un = await getCurrentWebview().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setDragging(true);
          } else if (payload.type === "leave") {
            setDragging(false);
          } else if (payload.type === "drop") {
            setDragging(false);
            const first = payload.paths?.[0];
            if (first) void addProjectByPath(first);
          }
        });
        if (cancelled) un();
        else unlisten = un;
      } catch {
        // Drag-drop is only available inside the Tauri webview.
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [addProjectByPath]);

  // Real-time daemon push events keep the UI fresh without polling.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    onDaemonEvent((event) => {
      switch (event.event) {
        case "snapshot_created":
        case "snapshot_updated":
        case "run_started":
        case "run_ended":
        case "restore_completed":
          void refreshActive("keep", true);
          void refreshProjectsQuiet();
          break;
        case "projects_changed":
          void refreshProjectsQuiet();
          break;
        case "watcher_error":
          pushToastRaw(
            "error",
            tRef.current.toastWatcherError,
            event.message ?? tRef.current.unknownError,
          );
          break;
        default:
          break;
      }
    })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Not running inside Tauri (e.g. plain browser preview).
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [pushToastRaw, refreshActive, refreshProjectsQuiet]);

  // Relative-time ticker + gentle fallback refresh in case an event is missed.
  useEffect(() => {
    let tick = 0;
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
      tick += 1;
      if (tick % 2 === 0 && document.visibilityState === "visible") {
        void refreshActive("keep", true);
        void refreshProjectsQuiet();
      }
    }, 15000);
    return () => window.clearInterval(timer);
  }, [refreshActive, refreshProjectsQuiet]);

  const handleSelect = useCallback((id: number) => {
    selectedIdRef.current = id;
    setSelectedId(id);
  }, []);

  // Keep the selection valid when the "Disimpan" filter hides it or a snapshot disappears.
  useEffect(() => {
    const pool = filter === "saved" ? snapshots.filter(isSnapshotSaved) : snapshots;
    if (pool.length === 0) {
      if (selectedId !== null) {
        selectedIdRef.current = null;
        setSelectedId(null);
      }
      return;
    }
    if (selectedId !== null && pool.some((snapshot) => snapshot.id === selectedId)) return;
    const next = pool[0].id;
    selectedIdRef.current = next;
    setSelectedId(next);
  }, [filter, snapshots, selectedId]);

  const resumeWatch = useCallback(async () => {
    const project = activeProjectRef.current;
    if (!project || !startBusy("watch")) return;
    try {
      await api.watchProject(project.root_path);
      pushToastRaw("success", tRef.current.toastResumed(project.name));
      await refreshProjectsQuiet();
      void refreshActive("keep", true);
    } catch (err) {
      pushError(tRef.current.toastResumeFailed, err);
    } finally {
      endBusy();
    }
  }, [endBusy, pushError, pushToastRaw, refreshActive, refreshProjectsQuiet, startBusy]);

  const stopWatching = useCallback(async () => {
    const project = activeProjectRef.current;
    if (!project || !startBusy("watch")) return;
    try {
      await api.unwatchProject(project.root_path);
      pushToastRaw("success", tRef.current.toastUnwatched(project.name));
      await refreshProjectsQuiet();
      void refreshActive("keep", true);
    } catch (err) {
      pushError(tRef.current.toastUnwatchFailed, err);
    } finally {
      endBusy();
    }
  }, [endBusy, pushError, pushToastRaw, refreshActive, refreshProjectsQuiet, startBusy]);

  const handleCheckpoint = useCallback(async () => {
    const root = activeRootRef.current;
    if (!root || !startBusy("checkpoint")) return;
    try {
      const snap = await api.createCheckpoint(root);
      const tt = tRef.current;
      pushToastRaw(
        "success",
        tt.toastCheckpoint(formatClock(snap.created_at), snapshotTitle(snap, tt)),
      );
      setNowMs(Date.now());
      await refreshActive("latest", true);
      await refreshProjectsQuiet();
    } catch (err) {
      pushError(tRef.current.toastCheckpointFailed, err);
    } finally {
      endBusy();
    }
  }, [endBusy, pushError, pushToastRaw, refreshActive, refreshProjectsQuiet, startBusy]);

  const handleTogglePinned = useCallback(
    async (snapshot: Snapshot) => {
      const root = activeRootRef.current;
      if (!root || !startBusy("pin")) return;
      try {
        const updated = await api.setSnapshotPinned(root, snapshot.id, !snapshot.pinned);
        const tt = tRef.current;
        pushToastRaw(
          "success",
          updated.pinned ? tt.toastPinned(snapshot.id) : tt.toastUnpinned(snapshot.id),
        );
        await refreshActive("keep", true);
      } catch (err) {
        pushError(tRef.current.toastPinFailed, err);
      } finally {
        endBusy();
      }
    },
    [endBusy, pushError, pushToastRaw, refreshActive, startBusy],
  );

  const handleSaveLabel = useCallback(
    async (snapshot: Snapshot, label: string | null) => {
      const root = activeRootRef.current;
      if (!root || !startBusy("label")) return;
      try {
        await api.setSnapshotLabel(root, snapshot.id, label);
        const tt = tRef.current;
        pushToastRaw(
          "success",
          label ? tt.toastLabelSaved(snapshot.id) : tt.toastLabelRemoved(snapshot.id),
        );
        setRenameTarget(null);
        await refreshActive("keep", true);
      } catch (err) {
        pushError(tRef.current.toastLabelFailed, err);
      } finally {
        endBusy();
      }
    },
    [endBusy, pushError, pushToastRaw, refreshActive, startBusy],
  );

  const executeRestore = useCallback(
    async (pending: PendingRestore) => {
      if (!startBusy("restore")) return;
      try {
        const reply = await api.restore(pending.args);
        if (reply.status === "ok") {
          setConflict(null);
          setActiveWarn(null);
          setResult(reply.result);
          setNowMs(Date.now());
          pushToastRaw("success", tRef.current.toastRestoreDone);
          await Promise.all([refreshActive("latest", true), refreshProjectsQuiet()]);
        } else if (reply.status === "conflict") {
          setActiveWarn(null);
          setConflict({ conflicts: reply.conflicts, pending });
        } else {
          setConflict(null);
          setActiveWarn({ lastActivityMs: reply.last_activity_ms, pending });
        }
      } catch (err) {
        pushError(tRef.current.toastRestoreFailed, err);
      } finally {
        endBusy();
      }
    },
    [endBusy, pushError, pushToastRaw, refreshActive, refreshProjectsQuiet, startBusy],
  );

  const requestFullRestore = useCallback(
    (snapshot: Snapshot) => {
      const root = activeRootRef.current;
      if (!root || busyRef.current) return;
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: snapshot.id,
          scope: { type: "full_project" },
          force: false,
          ignoreActive: false,
        },
        kind: "full",
      });
    },
    [executeRestore],
  );

  const requestFilesRestore = useCallback(
    (snapshot: Snapshot, relPaths: string[]) => {
      const root = activeRootRef.current;
      if (!root || busyRef.current || relPaths.length === 0) return;
      const scope: RestoreScope = { type: "only_files", rel_paths: relPaths };
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: snapshot.id,
          scope,
          force: false,
          ignoreActive: false,
        },
        kind: "files",
      });
    },
    [executeRestore],
  );

  const requestUndoRun = useCallback(
    (run: RunInfo, files?: string[]) => {
      const root = activeRootRef.current;
      if (!root || busyRef.current) return;
      const fileFilter = files && files.length > 0 ? files : null;
      const scope: RestoreScope = { type: "undo_run", run_id: run.id };
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: 0,
          scope,
          force: false,
          ignoreActive: false,
          filterRelPaths: fileFilter,
        },
        kind: "run",
        actor: run.actor,
      });
    },
    [executeRestore],
  );

  const forceRestore = useCallback(() => {
    if (!conflict) return;
    const pending = conflict.pending;
    void executeRestore({
      ...pending,
      args: { ...pending.args, force: true },
    });
  }, [conflict, executeRestore]);

  const continueActive = useCallback(() => {
    if (!activeWarn) return;
    const pending = activeWarn.pending;
    void executeRestore({
      ...pending,
      args: { ...pending.args, ignoreActive: true },
    });
  }, [activeWarn, executeRestore]);

  const handleAutostartChange = useCallback(
    async (enabled: boolean): Promise<void> => {
      try {
        const applied = await api.setAutostart(enabled);
        setBoot((prev) => (prev ? { ...prev, autostart_enabled: applied } : prev));
        pushToastRaw(
          "success",
          applied ? tRef.current.toastAutostartOn : tRef.current.toastAutostartOff,
        );
      } catch (err) {
        pushError(tRef.current.toastAutostartFailed, err);
      }
    },
    [pushError, pushToastRaw],
  );

  const handleGc = useCallback(async (): Promise<GcResult> => {
    const gc = await api.gc();
    pushToastRaw("success", tRef.current.toastGcDone(gc.snapshots_deleted, gc.blobs_deleted));
    void refreshActive("keep", true);
    void refreshProjectsQuiet();
    return gc;
  }, [pushToastRaw, refreshActive, refreshProjectsQuiet]);

  const handleOpenDataDir = useCallback(() => {
    void api.openDataDir().catch((err) => {
      pushError(tRef.current.toastOpenDataDirFailed, err);
    });
  }, [pushError]);

  const openSettings = useCallback(() => {
    setMcpOpen(false);
    setSettingsOpen(true);
  }, []);
  const closeSettings = useCallback(() => setSettingsOpen(false), []);
  const openMcp = useCallback(() => {
    setSettingsOpen(false);
    setMcpOpen(true);
  }, []);
  const closeMcp = useCallback(() => setMcpOpen(false), []);
  const openRename = useCallback((snapshot: Snapshot) => setRenameTarget(snapshot), []);
  const cancelRename = useCallback(() => {
    if (busyRef.current === "label") return;
    setRenameTarget(null);
  }, []);
  const closeResult = useCallback(() => setResult(null), []);
  const cancelConflict = useCallback(() => {
    if (busyRef.current === "restore") return;
    setConflict(null);
  }, []);
  const cancelActiveWarn = useCallback(() => {
    if (busyRef.current === "restore") return;
    setActiveWarn(null);
  }, []);

  const savedCount = useMemo(() => snapshots.filter(isSnapshotSaved).length, [snapshots]);
  const visibleSnapshots = useMemo(
    () => (filter === "saved" ? snapshots.filter(isSnapshotSaved) : snapshots),
    [snapshots, filter],
  );
  const selectedSnapshot = useMemo(
    () => visibleSnapshots.find((snapshot) => snapshot.id === selectedId) ?? visibleSnapshots[0] ?? null,
    [visibleSnapshots, selectedId],
  );

  return {
    boot,
    fatal,
    projects,
    activeProject,
    activeRoot,
    snapshots,
    visibleSnapshots,
    savedCount,
    selectedId,
    selectedSnapshot,
    runs,
    filter,
    setFilter,
    detailTab,
    setDetailTab,
    loading,
    busy,
    restoring: busy === "restore",
    nowMs,
    toasts,
    dismissToast,
    dragging,
    conflict,
    activeWarn,
    result,
    settingsOpen,
    mcpOpen,
    renameTarget,
    chooseProject,
    pickFolder,
    stopWatching,
    resumeWatch,
    handleSelect,
    handleCheckpoint,
    handleTogglePinned,
    handleSaveLabel,
    openRename,
    cancelRename,
    requestFullRestore,
    requestFilesRestore,
    requestUndoRun,
    forceRestore,
    continueActive,
    cancelConflict,
    cancelActiveWarn,
    closeResult,
    openSettings,
    closeSettings,
    openMcp,
    closeMcp,
    handleAutostartChange,
    handleGc,
    handleOpenDataDir,
  };
}
