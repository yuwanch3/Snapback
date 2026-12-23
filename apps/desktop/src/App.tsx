import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, onDaemonEvent, type RestoreArgs } from "./api";
import type {
  Bootstrap,
  ConflictFile,
  GcResult,
  ProjectInfo,
  RestoreResult,
  RestoreScope,
  RunInfo,
  Snapshot,
} from "./types";
import { errorText, formatClock, isSnapshotSaved } from "./format";
import { Timeline } from "./components/Timeline";
import { SnapshotCard } from "./components/SnapshotCard";
import { DetailPanel } from "./components/DetailPanel";
import {
  ActiveEditModal,
  ConflictModal,
  RestoreResultModal,
  SettingsModal,
} from "./components/Modals";
import { McpHelperModal } from "./components/McpHelper";
import {
  Button,
  IconFolder,
  IconGear,
  IconPlus,
  IconPlug,
  IconRefresh,
  IconShield,
  IconStar,
  IconX,
  Logo,
  Spinner,
  cx,
} from "./components/ui";

type ToastTone = "info" | "success" | "error";

interface ToastItem {
  id: number;
  tone: ToastTone;
  text: string;
}

interface PendingRestore {
  args: RestoreArgs;
  description: string;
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

export default function App() {
  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [fatal, setFatal] = useState<string | null>(null);
  const [projects, setProjects] = useState<ProjectInfo[]>([]);
  const [projectId, setProjectId] = useState<string | null>(null);
  const [snapshots, setSnapshots] = useState<Snapshot[]>([]);
  const [runs, setRuns] = useState<RunInfo[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [filter, setFilter] = useState<"all" | "saved">("all");
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [dragging, setDragging] = useState(false);
  const [conflict, setConflict] = useState<{ conflicts: ConflictFile[]; pending: PendingRestore } | null>(
    null,
  );
  const [activeWarn, setActiveWarn] = useState<{ lastActivityMs: number; pending: PendingRestore } | null>(
    null,
  );
  const [result, setResult] = useState<RestoreResult | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [mcpOpen, setMcpOpen] = useState(false);

  const snapshotsRef = useRef<Snapshot[]>([]);
  const selectedIdRef = useRef<number | null>(null);
  const activeRootRef = useRef<string | null>(null);
  const projectIdRef = useRef<string | null>(null);
  const toastSeq = useRef(0);

  const pushToast = useCallback((tone: ToastTone, text: string) => {
    const id = ++toastSeq.current;
    setToasts((prev) => [...prev.slice(-2), { id, tone, text }]);
    window.setTimeout(
      () => {
        setToasts((prev) => prev.filter((toast) => toast.id !== id));
      },
      tone === "error" ? 7000 : 4500,
    );
  }, []);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
  }, []);

  const activeProject = useMemo(
    () => projects.find((project) => project.id === projectId) ?? null,
    [projects, projectId],
  );
  const activeRoot = activeProject?.root_path ?? null;

  useEffect(() => {
    activeRootRef.current = activeRoot;
  }, [activeRoot]);

  useEffect(() => {
    projectIdRef.current = projectId;
  }, [projectId]);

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
          api.listSnapshots(root),
          api.listRuns(root),
        ]);
        if (activeRootRef.current !== root) return;
        applySnapshots(snaps, mode);
        setRuns(runList);
      } catch (err) {
        if (!quiet) pushToast("error", `Gagal memuat riwayat: ${errorText(err)}`);
      }
    },
    [applySnapshots, pushToast],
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
    setExpanded(false);
    setFilter("all");
    setConflict(null);
    setActiveWarn(null);
    setResult(null);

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
          api.listSnapshots(activeRoot),
          api.listRuns(activeRoot),
        ]);
        if (cancelled) return;
        applySnapshots(snaps, "latest");
        setRuns(runList);
      } catch (err) {
        if (!cancelled) pushToast("error", `Gagal memuat riwayat proyek: ${errorText(err)}`);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeRoot, applySnapshots, pushToast]);

  const addProjectByPath = useCallback(
    async (path: string) => {
      const trimmed = path.trim();
      if (!trimmed) return;
      setBusy("add");
      try {
        const info = await api.watchProject(trimmed);
        const list = await api.listProjects();
        setProjects(list);
        if (projectIdRef.current === info.id) {
          // Re-adding the already active project: just refresh its history.
          void refreshActive("keep", true);
          pushToast("success", `Sekarang memantau ${info.name}.`);
        } else {
          chooseProject(info.id);
          pushToast(
            "success",
            `Sekarang memantau ${info.name}. Setiap perubahan file akan direkam otomatis.`,
          );
        }
        setNowMs(Date.now());
      } catch (err) {
        pushToast("error", `Gagal memantau folder: ${errorText(err)}`);
      } finally {
        setBusy(null);
      }
    },
    [chooseProject, pushToast, refreshActive],
  );

  const pickFolder = useCallback(async () => {
    if (!isTauri()) {
      pushToast("info", "Pemilih folder hanya tersedia di aplikasi desktop Snapback.");
      return;
    }
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const selected = await open({
        directory: true,
        multiple: false,
        title: "Pilih folder proyek untuk dipantau",
      });
      if (typeof selected === "string") void addProjectByPath(selected);
    } catch (err) {
      pushToast("error", `Tidak bisa membuka dialog folder: ${errorText(err)}`);
    }
  }, [addProjectByPath, pushToast]);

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
          pushToast("error", `Watcher: ${event.message ?? "terjadi kesalahan"}`);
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
  }, [pushToast, refreshActive, refreshProjectsQuiet]);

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
    if (!activeProject) return;
    setBusy("watch");
    try {
      await api.watchProject(activeProject.root_path);
      pushToast("success", `Kembali memantau ${activeProject.name}.`);
      await refreshProjectsQuiet();
      void refreshActive("keep", true);
    } catch (err) {
      pushToast("error", `Gagal memulai pemantauan: ${errorText(err)}`);
    } finally {
      setBusy(null);
    }
  }, [activeProject, pushToast, refreshActive, refreshProjectsQuiet]);

  const handleCheckpoint = useCallback(async () => {
    const root = activeRootRef.current;
    if (!root || busy) return;
    setBusy("checkpoint");
    try {
      const snap = await api.createCheckpoint(root);
      pushToast(
        "success",
        `Titik aman tersimpan (${formatClock(snap.created_at)}): ${snap.summary}`,
      );
      setNowMs(Date.now());
      await refreshActive("latest", true);
      await refreshProjectsQuiet();
    } catch (err) {
      pushToast("error", `Gagal membuat titik aman: ${errorText(err)}`);
    } finally {
      setBusy(null);
    }
  }, [busy, pushToast, refreshActive, refreshProjectsQuiet]);

  const handleTogglePinned = useCallback(
    async (snapshot: Snapshot) => {
      const root = activeRootRef.current;
      if (!root || busy) return;
      setBusy("pin");
      try {
        const updated = await api.setSnapshotPinned(root, snapshot.id, !snapshot.pinned);
        pushToast(
          "success",
          updated.pinned
            ? `Titik #${snapshot.id} disimpan permanen dan aman dari pembersihan otomatis.`
            : `Titik #${snapshot.id} tidak lagi disimpan permanen.`,
        );
        await refreshActive("keep", true);
      } catch (err) {
        pushToast("error", `Gagal mengubah status simpan: ${errorText(err)}`);
      } finally {
        setBusy(null);
      }
    },
    [busy, pushToast, refreshActive],
  );

  const handleSaveLabel = useCallback(
    async (snapshot: Snapshot, label: string | null) => {
      const root = activeRootRef.current;
      if (!root || busy) return;
      setBusy("label");
      try {
        await api.setSnapshotLabel(root, snapshot.id, label);
        pushToast(
          "success",
          label
            ? `Label titik #${snapshot.id} disimpan.`
            : `Label titik #${snapshot.id} dihapus.`,
        );
        await refreshActive("keep", true);
      } catch (err) {
        pushToast("error", `Gagal menyimpan label: ${errorText(err)}`);
      } finally {
        setBusy(null);
      }
    },
    [busy, pushToast, refreshActive],
  );

  const executeRestore = useCallback(
    async (pending: PendingRestore) => {
      setBusy("restore");
      try {
        const reply = await api.restore(pending.args);
        if (reply.status === "ok") {
          setConflict(null);
          setActiveWarn(null);
          setResult(reply.result);
          setNowMs(Date.now());
          pushToast("success", "Restore selesai. Kondisi sebelumnya sudah diamankan lebih dulu.");
          await Promise.all([refreshActive("latest", true), refreshProjectsQuiet()]);
        } else if (reply.status === "conflict") {
          setActiveWarn(null);
          setConflict({ conflicts: reply.conflicts, pending });
        } else {
          setConflict(null);
          setActiveWarn({ lastActivityMs: reply.last_activity_ms, pending });
        }
      } catch (err) {
        pushToast("error", `Restore gagal: ${errorText(err)}`);
      } finally {
        setBusy(null);
      }
    },
    [pushToast, refreshActive, refreshProjectsQuiet],
  );

  const requestFullRestore = useCallback(
    (snapshot: Snapshot) => {
      const root = activeRootRef.current;
      if (!root || busy) return;
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: snapshot.id,
          scope: { type: "full_project" },
          force: false,
          ignoreActive: false,
        },
        description: `Balikin proyek ke titik ${formatClock(snapshot.created_at)} (#${snapshot.id})`,
      });
    },
    [busy, executeRestore],
  );

  const requestFilesRestore = useCallback(
    (snapshot: Snapshot, relPaths: string[]) => {
      const root = activeRootRef.current;
      if (!root || busy || relPaths.length === 0) return;
      const scope: RestoreScope = { type: "only_files", rel_paths: relPaths };
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: snapshot.id,
          scope,
          force: false,
          ignoreActive: false,
        },
        description: `Pulihkan ${relPaths.length} file ke titik ${formatClock(snapshot.created_at)} (#${snapshot.id})`,
      });
    },
    [busy, executeRestore],
  );

  const requestUndoRun = useCallback(
    (run: RunInfo, files?: string[]) => {
      const root = activeRootRef.current;
      if (!root || busy) return;
      const filter = files && files.length > 0 ? files : null;
      const scope: RestoreScope = { type: "undo_run", run_id: run.id };
      const label = run.task_summary ? `${run.actor} — ${run.task_summary}` : run.actor;
      void executeRestore({
        args: {
          rootPath: root,
          targetSnapshotId: 0,
          scope,
          force: false,
          ignoreActive: false,
          filterRelPaths: filter,
        },
        description: filter
          ? `Batalkan ${filter.length} file dari sesi ${run.actor}`
          : `Batalkan sesi ${label}`,
      });
    },
    [busy, executeRestore],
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
        pushToast(
          "success",
          applied
            ? "Snapback akan berjalan otomatis saat komputer menyala."
            : "Mode jalankan saat menyala dimatikan.",
        );
      } catch (err) {
        pushToast("error", `Gagal mengubah pengaturan autostart: ${errorText(err)}`);
      }
    },
    [pushToast],
  );

  const handleGc = useCallback(async (): Promise<GcResult> => {
    const gc = await api.gc();
    pushToast(
      "success",
      `Pembersihan selesai: ${gc.snapshots_deleted} snapshot dan ${gc.blobs_deleted} blob dihapus.`,
    );
    void refreshActive("keep", true);
    return gc;
  }, [pushToast, refreshActive]);

  const handleOpenDataDir = useCallback(() => {
    void api.openDataDir().catch((err) => {
      pushToast("error", `Gagal membuka folder data: ${errorText(err)}`);
    });
  }, [pushToast]);

  const savedCount = useMemo(() => snapshots.filter(isSnapshotSaved).length, [snapshots]);
  const visibleSnapshots = useMemo(
    () => (filter === "saved" ? snapshots.filter(isSnapshotSaved) : snapshots),
    [snapshots, filter],
  );
  const chronological = useMemo(() => [...visibleSnapshots].reverse(), [visibleSnapshots]);
  const restoring = busy === "restore";
  const isBusy = busy !== null;

  const statusInfo = useMemo(() => {
    if (!activeProject) return null;
    if (activeProject.active_runs > 0 || activeProject.active_agent) {
      return {
        tone: "active" as const,
        label: "Agent active",
        detail: activeProject.active_agent ?? `${activeProject.active_runs} sesi berjalan`,
      };
    }
    if (activeProject.watched) {
      return { tone: "watching" as const, label: "Watching", detail: null };
    }
    return { tone: "idle" as const, label: "Tidak dipantau", detail: null };
  }, [activeProject]);

  let content: React.ReactNode;
  if (fatal) {
    content = (
      <EmptyCard
        icon={<IconShield className="h-7 w-7" />}
        title="Tidak bisa terhubung ke daemon Snapback"
      >
        <p className="text-sm leading-relaxed text-ink-300">{fatal}</p>
        <p className="mt-2 text-xs leading-relaxed text-ink-400">
          Pastikan binary <code className="font-mono text-ink-300">snapback</code> (sidecar) ada di
          samping aplikasi, lalu coba muat ulang.
        </p>
        <Button variant="secondary" className="mt-4" onClick={() => window.location.reload()}>
          Muat ulang
        </Button>
      </EmptyCard>
    );
  } else if (!boot) {
    content = (
      <div className="flex flex-col items-center justify-center gap-3 py-20 text-sm text-ink-400">
        <Spinner className="h-5 w-5" />
        Menghubungkan ke Snapback…
      </div>
    );
  } else if (!activeProject) {
    content = (
      <EmptyCard
        icon={<IconFolder className="h-7 w-7" />}
        title="Belum ada proyek yang dipantau"
      >
        <p className="text-sm leading-relaxed text-ink-300">
          Seret folder proyek ke jendela ini, atau pilih folder untuk mulai diam-diam merekam
          riwayat file — tanpa perlu Git.
        </p>
        <Button variant="primary" className="mt-4" onClick={() => void pickFolder()} disabled={busy === "add"}>
          {busy === "add" ? <Spinner className="border-ink-950/30 border-t-ink-950" /> : <IconFolder />}
          Pilih Folder Proyek
        </Button>
        <p className="mt-3 text-[11px] leading-relaxed text-ink-400">
          File sensitif seperti <code className="font-mono">.env</code>, folder{" "}
          <code className="font-mono">node_modules</code>, dan file yang di-ignore{" "}
          <code className="font-mono">.gitignore</code> tidak pernah ikut dihapus atau disimpan.
        </p>
      </EmptyCard>
    );
  } else if (loading && snapshots.length === 0) {
    content = (
      <div className="flex flex-col items-center justify-center gap-3 py-20 text-sm text-ink-400">
        <Spinner className="h-5 w-5" />
        Memuat riwayat {activeProject.name}…
      </div>
    );
  } else if (snapshots.length === 0) {
    content = (
      <EmptyCard
        icon={<IconShield className="h-7 w-7" />}
        title="Belum ada snapshot untuk proyek ini"
      >
        <p className="text-sm leading-relaxed text-ink-300">
          {activeProject.watched
            ? "Pemantauan sudah aktif. Setiap gelombang edit file akan otomatis tersimpan sebagai snapshot, atau buat titik aman manual sekarang."
            : "Pemantauan sedang berhenti. Aktifkan lagi agar setiap perubahan file terekam otomatis, atau buat titik aman manual."}
        </p>
        <div className="mt-4 flex flex-wrap justify-center gap-2">
          <Button variant="primary" onClick={() => void handleCheckpoint()} disabled={isBusy}>
            {busy === "checkpoint" ? <Spinner className="border-ink-950/30 border-t-ink-950" /> : <IconPlus />}
            Buat Titik Aman Pertama
          </Button>
          {!activeProject.watched && (
            <Button variant="secondary" onClick={() => void resumeWatch()} disabled={isBusy}>
              Mulai Pantau
            </Button>
          )}
        </div>
      </EmptyCard>
    );
  } else {
    content = (
      <div className="space-y-3">
        <Timeline
          snapshots={chronological}
          selectedId={selectedId}
          onSelect={handleSelect}
          nowMs={nowMs}
        />

        <div className="flex flex-wrap items-center justify-between gap-2 px-1 pt-1">
          <div className="min-w-0">
            <h2 className="text-[11px] font-semibold uppercase tracking-wider text-ink-400">
              Riwayat titik aman
            </h2>
            <span className="text-[11px] text-ink-500">
              {filter === "saved"
                ? `${visibleSnapshots.length} dari ${snapshots.length} titik`
                : `${snapshots.length} titik terbaru`}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div
              className="inline-flex rounded-lg border border-ink-700 bg-ink-900 p-0.5"
              role="group"
              aria-label="Saring riwayat"
            >
              <button
                type="button"
                onClick={() => setFilter("all")}
                aria-pressed={filter === "all"}
                className={cx(
                  "rounded-md px-2 py-1 text-[11px] font-medium transition",
                  filter === "all"
                    ? "bg-ink-700 text-ink-100"
                    : "text-ink-400 hover:text-ink-200",
                )}
              >
                Semua
              </button>
              <button
                type="button"
                onClick={() => {
                  setFilter("saved");
                  setExpanded(false);
                }}
                aria-pressed={filter === "saved"}
                title="Hanya tampilkan snapshot yang disimpan permanen atau berlabel"
                className={cx(
                  "inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium transition",
                  filter === "saved"
                    ? "bg-amber-400/15 text-amber-300"
                    : "text-ink-400 hover:text-ink-200",
                )}
              >
                <IconStar filled={filter === "saved"} className="h-3 w-3" />
                Disimpan{savedCount > 0 ? ` (${savedCount})` : ""}
              </button>
            </div>
            <button
              type="button"
              onClick={() => void handleCheckpoint()}
              disabled={isBusy}
              title="Buat titik aman manual sekarang"
              className="inline-flex items-center gap-1 rounded-lg border border-ink-700 bg-ink-850 px-2 py-1 text-[11px] font-medium text-ink-200 transition hover:border-mint-500/50 hover:text-mint-400 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {busy === "checkpoint" ? (
                <Spinner className="h-3 w-3" />
              ) : (
                <IconPlus className="h-3 w-3" />
              )}
              Titik Aman
            </button>
          </div>
        </div>

        {visibleSnapshots.length === 0 ? (
          <section className="rounded-2xl border border-dashed border-ink-700 bg-ink-900/40 px-5 py-8 text-center">
            <IconStar className="mx-auto h-6 w-6 text-amber-300" />
            <p className="mt-2 text-sm font-medium text-ink-200">
              Belum ada titik yang disimpan permanen
            </p>
            <p className="mx-auto mt-1 max-w-sm text-xs leading-relaxed text-ink-400">
              Klik ikon bintang di kartu snapshot atau isi label pada detailnya supaya titik itu
              tidak dihapus pembersihan otomatis.
            </p>
            <Button variant="secondary" className="mt-4 !text-xs" onClick={() => setFilter("all")}>
              Tampilkan semua titik
            </Button>
          </section>
        ) : (
          <div className="space-y-2.5">
            {visibleSnapshots.map((snapshot) => {
              const isSelected = snapshot.id === selectedId;
              return (
                <SnapshotCard
                  key={snapshot.id}
                  snapshot={snapshot}
                  selected={isSelected}
                  expanded={expanded}
                  nowMs={nowMs}
                  busy={isBusy}
                  onSelect={() => handleSelect(snapshot.id)}
                  onToggleExpand={() => {
                    if (isSelected) setExpanded((open) => !open);
                    else {
                      handleSelect(snapshot.id);
                      setExpanded(true);
                    }
                  }}
                  onTogglePinned={() => void handleTogglePinned(snapshot)}
                  onRestore={() => requestFullRestore(snapshot)}
                >
                  {activeRoot && (
                    <DetailPanel
                      snapshot={snapshot}
                      rootPath={activeRoot}
                      runs={runs}
                      busy={isBusy}
                      nowMs={nowMs}
                      onSaveLabel={(label) => void handleSaveLabel(snapshot, label)}
                      onRestoreFiles={(relPaths) => requestFilesRestore(snapshot, relPaths)}
                      onUndoRun={(run, files) => requestUndoRun(run, files)}
                    />
                  )}
                </SnapshotCard>
              );
            })}
          </div>
        )}

        <p className="px-1 pt-1 text-center text-[11px] leading-relaxed text-ink-400">
          Semua data tersimpan lokal di komputermu. Sebelum menimpa file apa pun, Snapback selalu
          membuat cadangan aman lebih dulu.
        </p>
      </div>
    );
  }

  return (
    <div className="flex min-h-screen flex-col bg-ink-950 text-ink-100">
      <header className="sticky top-0 z-20 border-b border-ink-800/80 bg-ink-950/90 backdrop-blur">
        <div className="mx-auto flex max-w-3xl items-center gap-2 px-4 py-3">
          <Logo />
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-2">
              <select
                value={projectId ?? ""}
                onChange={(event) => chooseProject(event.target.value || null)}
                className="min-w-0 max-w-full flex-1 truncate rounded-lg border border-ink-700 bg-ink-850 px-2.5 py-1.5 text-sm font-medium text-ink-100 outline-none transition hover:border-ink-600 focus:border-mint-500/60"
                aria-label="Pilih proyek"
                disabled={projects.length === 0}
              >
                {projects.length === 0 && <option value="">Belum ada proyek</option>}
                {projects.map((project) => (
                  <option key={project.id} value={project.id} title={project.root_path}>
                    {project.name}
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() => void pickFolder()}
                disabled={busy === "add"}
                title="Tambah folder proyek untuk dipantau"
                className="inline-flex flex-none items-center gap-1.5 rounded-lg border border-ink-700 bg-ink-850 px-2.5 py-1.5 text-xs font-medium text-ink-200 transition hover:border-mint-500/50 hover:text-mint-400 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {busy === "add" ? <Spinner className="h-3.5 w-3.5" /> : <IconFolder className="h-3.5 w-3.5" />}
                Folder
              </button>
            </div>

            {activeProject && statusInfo && (
              <div className="mt-1 flex min-w-0 items-center gap-2">
                <span
                  className={cx(
                    "inline-flex flex-none items-center gap-1.5 rounded-md border px-1.5 py-0.5 text-[11px] font-medium leading-none",
                    statusInfo.tone === "idle"
                      ? "border-ink-700 bg-ink-900 text-ink-400"
                      : "border-mint-500/40 bg-mint-500/10 text-mint-400",
                  )}
                  title={activeProject.root_path}
                >
                  <span
                    className={cx(
                      "inline-block h-1.5 w-1.5 rounded-full",
                      statusInfo.tone === "idle" ? "bg-ink-400" : "bg-mint-400",
                      statusInfo.tone === "active" && "pulse-dot",
                    )}
                  />
                  {statusInfo.label}
                  {statusInfo.detail ? ` · ${statusInfo.detail}` : ""}
                </span>
                {!activeProject.watched && (
                  <button
                    type="button"
                    onClick={() => void resumeWatch()}
                    disabled={isBusy}
                    className="flex-none rounded-md border border-ink-700 px-1.5 py-0.5 text-[11px] text-ink-200 transition hover:border-mint-500/50 hover:text-mint-400 disabled:opacity-50"
                  >
                    Pantau lagi
                  </button>
                )}
                <span
                  className="min-w-0 flex-1 truncate text-[11px] text-ink-400"
                  title={activeProject.root_path}
                >
                  {activeProject.root_path}
                </span>
              </div>
            )}
          </div>
          <button
            type="button"
            title="Muat ulang riwayat"
            aria-label="Muat ulang riwayat"
            disabled={!activeProject}
            onClick={() => {
              void refreshActive("keep", false);
              void refreshProjectsQuiet();
            }}
            className="inline-flex h-8 w-8 flex-none items-center justify-center rounded-lg border border-transparent text-ink-300 transition hover:border-ink-700 hover:bg-ink-800 hover:text-ink-100 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <IconRefresh className={loading ? "animate-spin" : undefined} />
          </button>
          <button
            type="button"
            title="Asisten Koneksi MCP"
            aria-label="Asisten Koneksi MCP"
            onClick={() => setMcpOpen(true)}
            className="inline-flex h-8 w-8 flex-none items-center justify-center rounded-lg border border-transparent text-ink-300 transition hover:border-ink-700 hover:bg-ink-800 hover:text-ink-100"
          >
            <IconPlug />
          </button>
          <button
            type="button"
            title="Pengaturan"
            aria-label="Pengaturan"
            onClick={() => setSettingsOpen(true)}
            className="inline-flex h-8 w-8 flex-none items-center justify-center rounded-lg border border-transparent text-ink-300 transition hover:border-ink-700 hover:bg-ink-800 hover:text-ink-100"
          >
            <IconGear />
          </button>
        </div>
      </header>

      <main className="mx-auto w-full max-w-3xl flex-1 px-4 pb-20 pt-4">{content}</main>

      {/* Toasts */}
      <div className="pointer-events-none fixed bottom-4 left-1/2 z-[60] w-[min(92vw,28rem)] -translate-x-1/2 space-y-2">
        {toasts.map((toast) => (
          <div
            key={toast.id}
            role={toast.tone === "error" ? "alert" : "status"}
            className={cx(
              "pointer-events-auto flex items-start gap-2.5 rounded-xl border px-3.5 py-2.5 text-sm shadow-panel animate-fade-up backdrop-blur",
              toast.tone === "error"
                ? "border-rose-500/50 bg-rose-950/90 text-rose-100"
                : toast.tone === "success"
                  ? "border-mint-500/40 bg-ink-850/95 text-ink-100"
                  : "border-ink-600 bg-ink-850/95 text-ink-100",
            )}
          >
            <span
              className={cx(
                "mt-1.5 inline-block h-2 w-2 flex-none rounded-full",
                toast.tone === "error"
                  ? "bg-rose-400"
                  : toast.tone === "success"
                    ? "bg-mint-400"
                    : "bg-sky-400",
              )}
            />
            <span className="min-w-0 flex-1 break-words leading-snug">{toast.text}</span>
            <button
              type="button"
              aria-label="Tutup notifikasi"
              onClick={() => dismissToast(toast.id)}
              className="flex-none rounded-md p-0.5 text-ink-400 transition hover:bg-ink-800 hover:text-ink-100"
            >
              <IconX className="h-3.5 w-3.5" />
            </button>
          </div>
        ))}
      </div>

      {/* Drag-and-drop overlay */}
      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-[70] flex items-center justify-center bg-ink-950/80 p-6 backdrop-blur-sm">
          <div className="rounded-3xl border-2 border-dashed border-mint-500/70 bg-ink-900/90 px-8 py-10 text-center shadow-panel">
            <IconFolder className="mx-auto h-10 w-10 text-mint-400" />
            <p className="mt-3 text-lg font-semibold text-ink-100">Lepaskan folder proyek di sini</p>
            <p className="mt-1 text-sm text-ink-400">
              Snapback akan mulai memantau perubahannya secara otomatis.
            </p>
          </div>
        </div>
      )}

      {conflict && (
        <ConflictModal
          conflicts={conflict.conflicts}
          description={conflict.pending.description}
          busy={restoring}
          onCancel={() => {
            if (!restoring) setConflict(null);
          }}
          onForce={forceRestore}
        />
      )}
      {activeWarn && !conflict && (
        <ActiveEditModal
          lastActivityMs={activeWarn.lastActivityMs}
          description={activeWarn.pending.description}
          busy={restoring}
          onCancel={() => {
            if (!restoring) setActiveWarn(null);
          }}
          onContinue={continueActive}
        />
      )}
      {result && <RestoreResultModal result={result} onClose={() => setResult(null)} />}
      {settingsOpen && boot && (
        <SettingsModal
          version={boot.version}
          dataDir={boot.data_dir}
          autostart={boot.autostart_enabled}
          onClose={() => setSettingsOpen(false)}
          onAutostartChange={handleAutostartChange}
          onOpenDataDir={handleOpenDataDir}
          onGc={handleGc}
        />
      )}
      {mcpOpen && <McpHelperModal onClose={() => setMcpOpen(false)} />}
    </div>
  );
}

function EmptyCard({
  icon,
  title,
  children,
}: {
  icon: React.ReactNode;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <section className="mx-auto mt-6 max-w-md rounded-2xl border border-ink-800 bg-ink-900/70 px-6 py-8 text-center shadow-panel">
      <div className="mx-auto flex h-14 w-14 items-center justify-center rounded-2xl border border-mint-500/30 bg-mint-500/10 text-mint-400">
        {icon}
      </div>
      <h2 className="mt-4 text-lg font-semibold text-ink-100">{title}</h2>
      <div className="mt-2">{children}</div>
    </section>
  );
}
