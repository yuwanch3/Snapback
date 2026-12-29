// Thin typed bridge to the Tauri Rust commands (which forward everything to
// the local `snapbackd` daemon over IPC).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Bootstrap,
  BranchEvent,
  DaemonEvent,
  GcResult,
  GitStatus,
  McpPlanEntry,
  ProjectInfo,
  RestoreReply,
  RestoreScope,
  RunInfo,
  Snapshot,
  SnapshotDiff,
  SnapshotPurgeResult,
} from "./types";

export interface RestoreArgs {
  rootPath: string;
  targetSnapshotId: number;
  scope: RestoreScope;
  force: boolean;
  ignoreActive: boolean;
  filterRelPaths?: string[] | null;
  switchBranch?: boolean;
  ignoreBranchMismatch?: boolean;
}

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  listProjects: (includeDeleted = false) =>
    invoke<ProjectInfo[]>("list_projects", { includeDeleted }),
  ensureProject: (rootPath: string) => invoke<ProjectInfo>("ensure_project", { rootPath }),
  watchProject: (rootPath: string) => invoke<ProjectInfo>("watch_project", { rootPath }),
  refreshWatch: (rootPath: string) => invoke<ProjectInfo>("refresh_watch", { rootPath }),
  setWatchHidden: (rootPath: string, enabled: boolean) =>
    invoke<ProjectInfo>("set_watch_hidden", { rootPath, enabled }),
  unwatchProject: (rootPath: string) => invoke<ProjectInfo | null>("unwatch_project", { rootPath }),
  removeProject: (rootPath: string, permanent = false) =>
    invoke<unknown>("remove_project", { rootPath, permanent }),
  restoreProject: (rootPath: string) => invoke<ProjectInfo>("restore_project", { rootPath }),
  listSnapshots: (rootPath: string, limit = 0) =>
    invoke<Snapshot[]>("list_snapshots", { rootPath, limit }),
  listTrashedSnapshots: (rootPath: string, limit = 100) =>
    invoke<Snapshot[]>("list_trashed_snapshots", { rootPath, limit }),
  trashSnapshot: (rootPath: string, snapshotId: number) =>
    invoke<Snapshot>("trash_snapshot", { rootPath, snapshotId }),
  restoreTrashedSnapshot: (rootPath: string, snapshotId: number) =>
    invoke<Snapshot>("restore_trashed_snapshot", { rootPath, snapshotId }),
  purgeSnapshot: (rootPath: string, snapshotId: number) =>
    invoke<SnapshotPurgeResult>("purge_snapshot", { rootPath, snapshotId }),
  listRuns: (rootPath: string, limit = 40) => invoke<RunInfo[]>("list_runs", { rootPath, limit }),
  listBranches: (rootPath: string) => invoke<GitStatus>("list_branches", { rootPath }),
  createBranch: (rootPath: string, name: string, switchBranch = true) =>
    invoke<GitStatus>("create_branch", { rootPath, name, switch: switchBranch }),
  switchBranch: (rootPath: string, name: string) =>
    invoke<GitStatus>("switch_branch", { rootPath, name }),
  deleteBranch: (rootPath: string, name: string) =>
    invoke<GitStatus>("delete_branch", { rootPath, name }),
  listBranchEvents: (rootPath: string, limit = 100) =>
    invoke<BranchEvent[]>("list_branch_events", { rootPath, limit }),
  snapshotDiff: (rootPath: string, snapshotId: number) =>
    invoke<SnapshotDiff>("snapshot_diff", { rootPath, snapshotId }),
  setSnapshotPinned: (rootPath: string, snapshotId: number, pinned: boolean) =>
    invoke<Snapshot>("set_snapshot_pinned", { rootPath, snapshotId, pinned }),
  setSnapshotLabel: (rootPath: string, snapshotId: number, label: string | null) =>
    invoke<Snapshot>("set_snapshot_label", { rootPath, snapshotId, label }),
  createCheckpoint: (rootPath: string, label?: string) =>
    invoke<Snapshot>("create_checkpoint", { rootPath, label: label ?? null }),
  restore: (args: RestoreArgs) =>
    invoke<RestoreReply>("restore", args as unknown as Record<string, unknown>),
  gc: () => invoke<GcResult>("gc"),
  mcpPlan: () => invoke<McpPlanEntry[]>("mcp_plan"),
  mcpInstall: (client: string) => invoke<McpPlanEntry[]>("mcp_install", { client }),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  hideToTray: () => invoke<void>("hide_to_tray"),
  openDataDir: () => invoke<void>("open_data_dir"),
  openSupportPage: () => invoke<void>("open_support_page"),
};

/** Subscribe to daemon push events forwarded by the Tauri bridge. */
export async function onDaemonEvent(handler: (event: DaemonEvent) => void): Promise<UnlistenFn> {
  return listen<DaemonEvent>("snapback://event", (event) => handler(event.payload));
}
