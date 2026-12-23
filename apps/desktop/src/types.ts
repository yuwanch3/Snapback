// Shared types mirroring `snapback-protocol` (serialized as camelCase-free
// snake_case JSON directly from the Rust daemon).

export type FileChangeKind = "added" | "modified" | "deleted";

export interface FileChange {
  rel_path: string;
  kind: FileChangeKind;
  old_size: number | null;
  new_size: number | null;
}

export interface SnapshotFileEntry {
  rel_path: string;
  blob_hash: string;
  size_bytes: number;
  is_executable: boolean;
}

export interface Snapshot {
  id: number;
  project_id: string;
  run_id: string | null;
  created_at: number;
  source: string;
  label: string | null;
  summary: string;
  changed_count: number;
  is_safety_backup: boolean;
  pinned: boolean;
  files: SnapshotFileEntry[];
  changes: FileChange[];
}

export interface RunInfo {
  id: string;
  project_id: string;
  parent_run_id: string | null;
  actor: string;
  task_summary: string | null;
  started_at: number;
  ended_at: number | null;
  touched_files: FileChange[];
  active: boolean;
}

export interface ProjectInfo {
  id: string;
  name: string;
  root_path: string;
  created_at: number;
  watched: boolean;
  active_agent: string | null;
  last_activity_ms: number | null;
  snapshot_count: number;
  active_runs: number;
  latest_summary: string | null;
}

export interface ConflictFile {
  rel_path: string;
  current_hash: string | null;
  expected_hash: string | null;
  reason: string;
}

export interface RestoreResult {
  snapshot_id: number;
  restored_files: string[];
  deleted_files: string[];
  skipped_files: string[];
  safety_backup_id: number | null;
  post_restore_snapshot_id: number | null;
  summary: string;
  message_for_ai: string;
}

export type RestoreScope =
  | { type: "full_project" }
  | { type: "only_files"; rel_paths: string[] }
  | { type: "undo_run"; run_id: string };

export type RestoreReply =
  | { status: "ok"; result: RestoreResult }
  | { status: "conflict"; conflicts: ConflictFile[] }
  | { status: "active_edit_warning"; last_activity_ms: number };

export interface Bootstrap {
  version: string;
  data_dir: string;
  projects: ProjectInfo[];
  autostart_enabled: boolean;
}

export interface DaemonEvent {
  event:
    | "snapshot_created"
    | "snapshot_updated"
    | "run_started"
    | "run_ended"
    | "restore_completed"
    | "watcher_error"
    | "projects_changed";
  root_path?: string;
  snapshot?: Snapshot;
  run?: RunInfo;
  result?: RestoreResult;
  message?: string;
  projects?: ProjectInfo[];
}

export interface McpPlanEntry {
  client: string;
  label: string;
  config_path: string;
  file_exists: boolean;
  status: string;
  installed?: boolean;
  changed?: boolean;
  snippet: unknown;
  backup_path?: string | null;
}

export interface SnapshotDiff {
  snapshot_id: number;
  previous_snapshot_id: number | null;
  files: {
    rel_path: string;
    change: FileChangeKind;
    is_binary: boolean;
    diff: string;
    old_size: number | null;
    new_size: number | null;
  }[];
}

export interface GcResult {
  snapshots_deleted: number;
  blobs_deleted: number;
  bytes_reclaimed: number;
}

export interface RestoreRequest {
  rootPath: string;
  targetSnapshotId: number;
  scope: RestoreScope;
  force: boolean;
  ignoreActive: boolean;
  /** Optional file filter applied to `undo_run`. */
  filterRelPaths?: string[] | null;
}
