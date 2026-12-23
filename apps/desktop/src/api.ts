// Thin typed bridge to the Tauri Rust commands (which forward everything to
// the local `snapbackd` daemon over IPC).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Bootstrap,
  DaemonEvent,
  GcResult,
  McpPlanEntry,
  ProjectInfo,
  RestoreReply,
  RestoreScope,
  RunInfo,
  Snapshot,
  SnapshotDiff,
} from "./types";

export interface RestoreArgs {
  rootPath: string;
  targetSnapshotId: number;
  scope: RestoreScope;
  force: boolean;
  ignoreActive: boolean;
  filterRelPaths?: string[] | null;
}

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  listProjects: () => invoke<ProjectInfo[]>("list_projects"),
  ensureProject: (rootPath: string) => invoke<ProjectInfo>("ensure_project", { rootPath }),
  watchProject: (rootPath: string) => invoke<ProjectInfo>("watch_project", { rootPath }),
  unwatchProject: (rootPath: string) => invoke<ProjectInfo | null>("unwatch_project", { rootPath }),
  listSnapshots: (rootPath: string, limit = 60) =>
    invoke<Snapshot[]>("list_snapshots", { rootPath, limit }),
  listRuns: (rootPath: string, limit = 40) => invoke<RunInfo[]>("list_runs", { rootPath, limit }),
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
};

/** Subscribe to daemon push events forwarded by the Tauri bridge. */
export async function onDaemonEvent(handler: (event: DaemonEvent) => void): Promise<UnlistenFn> {
  return listen<DaemonEvent>("snapback://event", (event) => handler(event.payload));
}
