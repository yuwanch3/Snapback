//! SQLite metadata store: projects, agent runs, snapshots, snapshot manifests.

use crate::CoreError;
use rusqlite::{params, Connection, OptionalExtension};
use snapback_protocol::{
    BranchEvent, BranchEventKind, ProjectInfo, RunInfo, Snapshot, SnapshotFileEntry,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    root_path   TEXT NOT NULL UNIQUE,
    created_at  INTEGER NOT NULL,
    deleted_at  INTEGER,
    watch_hidden INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS agent_runs (
    id             TEXT PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_run_id  TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
    actor          TEXT NOT NULL,
    task_summary   TEXT,
    started_at     INTEGER NOT NULL,
    ended_at       INTEGER
);

CREATE TABLE IF NOT EXISTS snapshots (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id       TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    run_id           TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
    created_at       INTEGER NOT NULL,
    source           TEXT NOT NULL,
    label            TEXT,
    summary          TEXT NOT NULL,
    changed_count    INTEGER NOT NULL,
    is_safety_backup INTEGER NOT NULL DEFAULT 0,
    pinned           INTEGER NOT NULL DEFAULT 0,
    git_branch       TEXT,
    git_head         TEXT,
    deleted_at       INTEGER
);

CREATE TABLE IF NOT EXISTS snapshot_files (
    snapshot_id   INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    rel_path      TEXT NOT NULL,
    blob_hash     TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    is_executable INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (snapshot_id, rel_path)
);

CREATE TABLE IF NOT EXISTS branch_events (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id       TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    run_id           TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
    created_at       INTEGER NOT NULL,
    kind             TEXT NOT NULL,
    branch           TEXT NOT NULL,
    previous_branch  TEXT,
    source           TEXT NOT NULL,
    summary          TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_snapshots_project_time ON snapshots(project_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_agent_runs_project ON agent_runs(project_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_snapshot_files_hash ON snapshot_files(blob_hash);
CREATE INDEX IF NOT EXISTS idx_snapshots_run ON snapshots(run_id);
CREATE INDEX IF NOT EXISTS idx_branch_events_project_time ON branch_events(project_id, created_at DESC);
"#;

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, CoreError> {
        // WAL keeps the single daemon writer fast and crash-safe.
        let _ = conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()));
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;",
        )?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Self { conn })
    }

    // ------------------------------------------------------------------ projects

    /// Insert a project if missing and return its record. Selecting a folder
    /// that was previously removed from Snapback revives its history.
    pub fn upsert_project(&self, root_path: &str, name: &str) -> Result<ProjectInfo, CoreError> {
        if let Some(existing) = self.get_project_any(root_path)? {
            if existing.deleted_at.is_some() {
                self.conn.execute(
                    "UPDATE projects SET deleted_at = NULL WHERE id = ?1",
                    params![existing.id],
                )?;
                return self
                    .get_project_any(root_path)?
                    .ok_or_else(|| CoreError::Invalid("project gagal dipulihkan".into()));
            }
            return Ok(existing);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let created_at = now_ms();
        self.conn.execute(
            "INSERT INTO projects (id, name, root_path, created_at, deleted_at) VALUES (?1, ?2, ?3, ?4, NULL)",
            params![id, name, root_path, created_at],
        )?;
        self.get_project(root_path)?
            .ok_or_else(|| CoreError::Invalid("project gagal dibuat".into()))
    }

    /// Active project by root path.
    pub fn get_project(&self, root_path: &str) -> Result<Option<ProjectInfo>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, root_path, created_at, deleted_at, watch_hidden FROM projects
                 WHERE root_path = ?1 AND deleted_at IS NULL",
                params![root_path],
                project_from_row,
            )
            .optional()?;
        Ok(row.map(|mut p| {
            p.snapshot_count = self.snapshot_count(&p.id).unwrap_or(0);
            p
        }))
    }

    /// Project by root path including soft-deleted ones (used by trash/revive).
    pub fn get_project_any(&self, root_path: &str) -> Result<Option<ProjectInfo>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, root_path, created_at, deleted_at, watch_hidden FROM projects WHERE root_path = ?1",
                params![root_path],
                project_from_row,
            )
            .optional()?;
        Ok(row.map(|mut p| {
            p.snapshot_count = self.snapshot_count(&p.id).unwrap_or(0);
            p
        }))
    }

    pub fn get_project_by_id(&self, id: &str) -> Result<Option<ProjectInfo>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, root_path, created_at, deleted_at, watch_hidden FROM projects WHERE id = ?1",
                params![id],
                project_from_row,
            )
            .optional()?;
        Ok(row.map(|mut p| {
            p.snapshot_count = self.snapshot_count(&p.id).unwrap_or(0);
            p
        }))
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectInfo>, CoreError> {
        self.list_projects_with_deleted(false)
    }

    pub fn list_projects_with_deleted(
        &self,
        include_deleted: bool,
    ) -> Result<Vec<ProjectInfo>, CoreError> {
        let sql = if include_deleted {
            "SELECT id, name, root_path, created_at, deleted_at, watch_hidden FROM projects ORDER BY created_at DESC"
        } else {
            "SELECT id, name, root_path, created_at, deleted_at, watch_hidden FROM projects WHERE deleted_at IS NULL ORDER BY created_at DESC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], project_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let mut p = row?;
            p.snapshot_count = self.snapshot_count(&p.id).unwrap_or(0);
            out.push(p);
        }
        Ok(out)
    }

    /// Soft-remove or permanently forget a project. Never touches user files.
    pub fn remove_project(
        &mut self,
        root_path: &str,
        permanent: bool,
    ) -> Result<Option<ProjectInfo>, CoreError> {
        let Some(project) = self.get_project_any(root_path)? else {
            return Ok(None);
        };
        if permanent {
            self.conn
                .execute("DELETE FROM projects WHERE id = ?1", params![project.id])?;
            return Ok(Some(project));
        }
        self.conn.execute(
            "UPDATE projects SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            params![now_ms(), project.id],
        )?;
        self.get_project_any(root_path)
    }

    pub fn restore_project(&self, root_path: &str) -> Result<Option<ProjectInfo>, CoreError> {
        let Some(project) = self.get_project_any(root_path)? else {
            return Ok(None);
        };
        if project.deleted_at.is_some() {
            self.conn.execute(
                "UPDATE projects SET deleted_at = NULL WHERE id = ?1",
                params![project.id],
            )?;
        }
        self.get_project_any(root_path)
    }

    /// Enable/disable hidden-folder watching for one project.
    pub fn set_project_watch_hidden(
        &self,
        project_id: &str,
        enabled: bool,
    ) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE projects SET watch_hidden = ?1 WHERE id = ?2",
            params![if enabled { 1 } else { 0 }, project_id],
        )?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------ runs

    #[allow(clippy::too_many_arguments)]
    pub fn insert_run(
        &self,
        project_id: &str,
        parent_run_id: Option<&str>,
        actor: &str,
        task_summary: Option<&str>,
        started_at: i64,
    ) -> Result<RunInfo, CoreError> {
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO agent_runs (id, project_id, parent_run_id, actor, task_summary, started_at, ended_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![id, project_id, parent_run_id, actor, task_summary, started_at],
        )?;
        Ok(RunInfo {
            id,
            project_id: project_id.to_string(),
            parent_run_id: parent_run_id.map(ToOwned::to_owned),
            actor: actor.to_string(),
            task_summary: task_summary.map(ToOwned::to_owned),
            started_at,
            ended_at: None,
            touched_files: Vec::new(),
            active: true,
        })
    }

    pub fn end_run(&self, run_id: &str, ended_at: i64) -> Result<RunInfo, CoreError> {
        let changed = self.conn.execute(
            "UPDATE agent_runs SET ended_at = ?1 WHERE id = ?2 AND ended_at IS NULL",
            params![ended_at, run_id],
        )?;
        if changed == 0 {
            return Err(CoreError::Invalid(format!(
                "run {run_id} tidak ditemukan atau sudah berakhir"
            )));
        }
        self.get_run(run_id)?
            .ok_or_else(|| CoreError::RunNotFound(run_id.to_string()))
    }

    pub fn get_run(&self, run_id: &str) -> Result<Option<RunInfo>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, project_id, parent_run_id, actor, task_summary, started_at, ended_at
                 FROM agent_runs WHERE id = ?1",
                params![run_id],
                run_from_row,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_runs(&self, project_id: &str, limit: usize) -> Result<Vec<RunInfo>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, parent_run_id, actor, task_summary, started_at, ended_at
             FROM agent_runs WHERE project_id = ?1
             ORDER BY started_at DESC, rowid DESC LIMIT ?2",
        )?;
        let lim = if limit == 0 { -1 } else { limit as i64 };
        let rows = stmt.query_map(params![project_id, lim], run_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_active_runs(&self, project_id: &str) -> Result<Vec<RunInfo>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, parent_run_id, actor, task_summary, started_at, ended_at
             FROM agent_runs WHERE project_id = ?1 AND ended_at IS NULL
             ORDER BY started_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![project_id], run_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn active_run_count(&self, project_id: &str) -> Result<u64, CoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM agent_runs WHERE project_id = ?1 AND ended_at IS NULL",
            params![project_id],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    // ------------------------------------------------------------------ snapshots

    #[allow(clippy::too_many_arguments)]
    pub fn insert_snapshot(
        &mut self,
        project_id: &str,
        run_id: Option<&str>,
        created_at: i64,
        source: &str,
        label: Option<&str>,
        summary: &str,
        changed_count: u64,
        is_safety_backup: bool,
        files: &[SnapshotFileEntry],
        git_branch: Option<&str>,
        git_head: Option<&str>,
    ) -> Result<Snapshot, CoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO snapshots (project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, NULL)",
            params![
                project_id,
                run_id,
                created_at,
                source,
                label,
                summary,
                changed_count as i64,
                if is_safety_backup { 1 } else { 0 },
                git_branch,
                git_head,
            ],
        )?;
        let id = tx.last_insert_rowid();
        {
            let mut stmt = tx.prepare(
                "INSERT INTO snapshot_files (snapshot_id, rel_path, blob_hash, size_bytes, is_executable)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for entry in files {
                stmt.execute(params![
                    id,
                    entry.rel_path,
                    entry.blob_hash,
                    entry.size_bytes as i64,
                    if entry.is_executable { 1 } else { 0 }
                ])?;
            }
        }
        tx.commit()?;
        Ok(Snapshot {
            id,
            project_id: project_id.to_string(),
            run_id: run_id.map(ToOwned::to_owned),
            created_at,
            source: source.to_string(),
            label: label.map(ToOwned::to_owned),
            summary: summary.to_string(),
            changed_count,
            is_safety_backup,
            pinned: false,
            git_branch: git_branch.map(ToOwned::to_owned),
            git_head: git_head.map(ToOwned::to_owned),
            deleted_at: None,
            files: files.to_vec(),
            changes: Vec::new(),
        })
    }

    pub fn get_snapshot(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<Option<Snapshot>, CoreError> {
        self.get_snapshot_inner(project_id, snapshot_id, false)
    }

    /// Fetch a snapshot regardless of whether it is in the trash.
    pub fn get_snapshot_any(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<Option<Snapshot>, CoreError> {
        self.get_snapshot_inner(project_id, snapshot_id, true)
    }

    fn get_snapshot_inner(
        &self,
        project_id: &str,
        snapshot_id: i64,
        include_deleted: bool,
    ) -> Result<Option<Snapshot>, CoreError> {
        let sql = if include_deleted {
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
             FROM snapshots WHERE project_id = ?1 AND id = ?2"
        } else {
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
             FROM snapshots WHERE project_id = ?1 AND id = ?2 AND deleted_at IS NULL"
        };
        let row = self
            .conn
            .query_row(sql, params![project_id, snapshot_id], snapshot_from_row)
            .optional()?;
        match row {
            Some(mut snap) => {
                snap.files = self.load_snapshot_files(snap.id)?;
                Ok(Some(snap))
            }
            None => Ok(None),
        }
    }

    /// List active snapshots newest-first. `limit == 0` means no limit.
    pub fn list_snapshots(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
             FROM snapshots WHERE project_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        let lim = if limit == 0 { -1 } else { limit as i64 };
        let rows = stmt.query_map(params![project_id, lim], snapshot_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let mut snap = row?;
            snap.files = self.load_snapshot_files(snap.id)?;
            out.push(snap);
        }
        Ok(out)
    }

    pub fn latest_snapshot(&self, project_id: &str) -> Result<Option<Snapshot>, CoreError> {
        Ok(self.list_snapshots(project_id, 1)?.into_iter().next())
    }

    /// The snapshot immediately older than `(created_at, id)`.
    pub fn previous_snapshot(
        &self,
        project_id: &str,
        created_at: i64,
        id: i64,
    ) -> Result<Option<Snapshot>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
                 FROM snapshots
                 WHERE project_id = ?1 AND deleted_at IS NULL
                   AND (created_at < ?2 OR (created_at = ?2 AND id < ?3))
                 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![project_id, created_at, id],
                snapshot_from_row,
            )
            .optional()?;
        match row {
            Some(mut snap) => {
                snap.files = self.load_snapshot_files(snap.id)?;
                Ok(Some(snap))
            }
            None => Ok(None),
        }
    }

    pub fn snapshots_for_run(&self, run_id: &str) -> Result<Vec<Snapshot>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
             FROM snapshots WHERE run_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![run_id], snapshot_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let mut snap = row?;
            snap.files = self.load_snapshot_files(snap.id)?;
            out.push(snap);
        }
        Ok(out)
    }

    pub fn snapshot_count(&self, project_id: &str) -> Result<u64, CoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM snapshots WHERE project_id = ?1 AND deleted_at IS NULL",
            params![project_id],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    /// Move an active snapshot to the trash. Returns false when not found.
    pub fn trash_snapshot(&self, project_id: &str, snapshot_id: i64) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE snapshots SET deleted_at = ?1
             WHERE id = ?2 AND project_id = ?3 AND deleted_at IS NULL",
            params![now_ms(), snapshot_id, project_id],
        )?;
        Ok(changed > 0)
    }

    /// Recover a trashed snapshot. Returns false when not found/not trashed.
    pub fn restore_trashed_snapshot(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE snapshots SET deleted_at = NULL
             WHERE id = ?1 AND project_id = ?2 AND deleted_at IS NOT NULL",
            params![snapshot_id, project_id],
        )?;
        Ok(changed > 0)
    }

    pub fn list_trashed_snapshots(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned, git_branch, git_head, deleted_at
             FROM snapshots WHERE project_id = ?1 AND deleted_at IS NOT NULL
             ORDER BY deleted_at DESC, id DESC LIMIT ?2",
        )?;
        let lim = if limit == 0 { -1 } else { limit as i64 };
        let rows = stmt.query_map(params![project_id, lim], snapshot_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let mut snap = row?;
            snap.files = self.load_snapshot_files(snap.id)?;
            out.push(snap);
        }
        Ok(out)
    }

    /// Permanently remove a snapshot (active or trashed).
    pub fn purge_snapshot(
        &mut self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "DELETE FROM snapshots WHERE id = ?1 AND project_id = ?2",
            params![snapshot_id, project_id],
        )?;
        Ok(changed > 0)
    }

    /// Toggle the permanent-save flag of one snapshot owned by `project_id`.
    /// Returns `false` when no matching snapshot exists.
    pub fn set_snapshot_pinned(
        &self,
        project_id: &str,
        snapshot_id: i64,
        pinned: bool,
    ) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE snapshots SET pinned = ?1 WHERE id = ?2 AND project_id = ?3",
            params![if pinned { 1 } else { 0 }, snapshot_id, project_id],
        )?;
        Ok(changed > 0)
    }

    /// Replace or clear the manual label of one snapshot owned by `project_id`.
    /// Returns `false` when no matching snapshot exists.
    pub fn set_snapshot_label(
        &self,
        project_id: &str,
        snapshot_id: i64,
        label: Option<&str>,
    ) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE snapshots SET label = ?1 WHERE id = ?2 AND project_id = ?3",
            params![label, snapshot_id, project_id],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_snapshot(&mut self, snapshot_id: i64) -> Result<bool, CoreError> {
        let changed = self
            .conn
            .execute("DELETE FROM snapshots WHERE id = ?1", params![snapshot_id])?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------ branch events

    #[allow(clippy::too_many_arguments)]
    pub fn insert_branch_event(
        &self,
        project_id: &str,
        run_id: Option<&str>,
        created_at: i64,
        kind: BranchEventKind,
        branch: &str,
        previous_branch: Option<&str>,
        source: &str,
        summary: &str,
    ) -> Result<BranchEvent, CoreError> {
        let kind_text = match kind {
            BranchEventKind::Created => "created",
            BranchEventKind::Switched => "switched",
            BranchEventKind::Deleted => "deleted",
            BranchEventKind::Detached => "detached",
        };
        self.conn.execute(
            "INSERT INTO branch_events (project_id, run_id, created_at, kind, branch, previous_branch, source, summary)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                run_id,
                created_at,
                kind_text,
                branch,
                previous_branch,
                source,
                summary
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(BranchEvent {
            id,
            project_id: project_id.to_string(),
            run_id: run_id.map(ToOwned::to_owned),
            created_at,
            kind,
            branch: branch.to_string(),
            previous_branch: previous_branch.map(ToOwned::to_owned),
            source: source.to_string(),
            summary: summary.to_string(),
        })
    }

    pub fn list_branch_events(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<BranchEvent>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, run_id, created_at, kind, branch, previous_branch, source, summary
             FROM branch_events WHERE project_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2",
        )?;
        let lim = if limit == 0 { -1 } else { limit as i64 };
        let rows = stmt.query_map(params![project_id, lim], |row| {
            let kind_text: String = row.get(4)?;
            let kind = match kind_text.as_str() {
                "created" => BranchEventKind::Created,
                "switched" => BranchEventKind::Switched,
                "deleted" => BranchEventKind::Deleted,
                _ => BranchEventKind::Detached,
            };
            Ok(BranchEvent {
                id: row.get(0)?,
                project_id: row.get(1)?,
                run_id: row.get(2)?,
                created_at: row.get(3)?,
                kind,
                branch: row.get(5)?,
                previous_branch: row.get(6)?,
                source: row.get(7)?,
                summary: row.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Referenced blob hashes grouped by project id (for GC).
    pub fn referenced_hashes_by_project(&self) -> Result<HashMap<String, HashSet<String>>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT s.project_id, f.blob_hash
             FROM snapshot_files f JOIN snapshots s ON s.id = f.snapshot_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map: HashMap<String, HashSet<String>> = HashMap::new();
        for row in rows {
            let (project_id, hash) = row?;
            map.entry(project_id).or_default().insert(hash);
        }
        Ok(map)
    }

    fn load_snapshot_files(&self, snapshot_id: i64) -> Result<Vec<SnapshotFileEntry>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT rel_path, blob_hash, size_bytes, is_executable
             FROM snapshot_files WHERE snapshot_id = ?1 ORDER BY rel_path ASC",
        )?;
        let rows = stmt.query_map(params![snapshot_id], |row| {
            Ok(SnapshotFileEntry {
                rel_path: row.get(0)?,
                blob_hash: row.get(1)?,
                size_bytes: row.get::<_, i64>(2)?.max(0) as u64,
                is_executable: row.get::<_, i64>(3)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, CoreError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for col in rows {
        if col? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn migrate(conn: &Connection) -> Result<(), CoreError> {
    // Additive migrations for databases created before newer columns existed.
    if !table_has_column(conn, "snapshot_files", "is_executable")? {
        conn.execute(
            "ALTER TABLE snapshot_files ADD COLUMN is_executable INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !table_has_column(conn, "snapshots", "pinned")? {
        conn.execute(
            "ALTER TABLE snapshots ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !table_has_column(conn, "snapshots", "git_branch")? {
        conn.execute("ALTER TABLE snapshots ADD COLUMN git_branch TEXT", [])?;
    }
    if !table_has_column(conn, "snapshots", "git_head")? {
        conn.execute("ALTER TABLE snapshots ADD COLUMN git_head TEXT", [])?;
    }
    if !table_has_column(conn, "snapshots", "deleted_at")? {
        conn.execute("ALTER TABLE snapshots ADD COLUMN deleted_at INTEGER", [])?;
    }
    if !table_has_column(conn, "projects", "deleted_at")? {
        conn.execute("ALTER TABLE projects ADD COLUMN deleted_at INTEGER", [])?;
    }
    if !table_has_column(conn, "projects", "watch_hidden")? {
        conn.execute(
            "ALTER TABLE projects ADD COLUMN watch_hidden INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS branch_events (
            id               INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id       TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            run_id           TEXT REFERENCES agent_runs(id) ON DELETE SET NULL,
            created_at       INTEGER NOT NULL,
            kind             TEXT NOT NULL,
            branch           TEXT NOT NULL,
            previous_branch  TEXT,
            source           TEXT NOT NULL,
            summary          TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_branch_events_project_time
            ON branch_events(project_id, created_at DESC);",
    )?;
    Ok(())
}

fn project_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectInfo> {
    Ok(ProjectInfo {
        id: row.get(0)?,
        name: row.get(1)?,
        root_path: row.get(2)?,
        created_at: row.get(3)?,
        watched: false,
        active_agent: None,
        last_activity_ms: None,
        snapshot_count: 0,
        active_runs: 0,
        latest_summary: None,
        deleted_at: row.get(4)?,
        watch_hidden: row.get::<_, i64>(5)? != 0,
    })
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunInfo> {
    let ended_at: Option<i64> = row.get(6)?;
    Ok(RunInfo {
        id: row.get(0)?,
        project_id: row.get(1)?,
        parent_run_id: row.get(2)?,
        actor: row.get(3)?,
        task_summary: row.get(4)?,
        started_at: row.get(5)?,
        ended_at,
        touched_files: Vec::new(),
        active: ended_at.is_none(),
    })
}

fn snapshot_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        id: row.get(0)?,
        project_id: row.get(1)?,
        run_id: row.get(2)?,
        created_at: row.get(3)?,
        source: row.get(4)?,
        label: row.get(5)?,
        summary: row.get(6)?,
        changed_count: row.get::<_, i64>(7)?.max(0) as u64,
        is_safety_backup: row.get::<_, i64>(8)? != 0,
        pinned: row.get::<_, i64>(9)? != 0,
        git_branch: row.get(10)?,
        git_head: row.get(11)?,
        deleted_at: row.get(12)?,
        files: Vec::new(),
        changes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_adds_new_columns_to_old_schema() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                root_path TEXT NOT NULL UNIQUE,
                created_at INTEGER NOT NULL
             );
             CREATE TABLE snapshots (
                id               INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id       TEXT NOT NULL,
                run_id           TEXT,
                created_at       INTEGER NOT NULL,
                source           TEXT NOT NULL,
                label            TEXT,
                summary          TEXT NOT NULL,
                changed_count    INTEGER NOT NULL,
                is_safety_backup INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE snapshot_files (
                snapshot_id   INTEGER NOT NULL,
                rel_path      TEXT NOT NULL,
                blob_hash     TEXT NOT NULL,
                size_bytes    INTEGER NOT NULL,
                PRIMARY KEY (snapshot_id, rel_path)
             );
             INSERT INTO snapshots (project_id, created_at, source, summary, changed_count)
             VALUES ('p', 1, 'manual', 'lama', 0);",
        )
        .unwrap();

        migrate(&conn).unwrap();
        // Running it again must be a no-op.
        migrate(&conn).unwrap();

        assert!(table_has_column(&conn, "snapshots", "pinned").unwrap());
        assert!(table_has_column(&conn, "snapshots", "git_branch").unwrap());
        assert!(table_has_column(&conn, "snapshots", "git_head").unwrap());
        assert!(table_has_column(&conn, "snapshots", "deleted_at").unwrap());
        assert!(table_has_column(&conn, "projects", "deleted_at").unwrap());
        assert!(table_has_column(&conn, "projects", "watch_hidden").unwrap());
        assert!(table_has_column(&conn, "snapshot_files", "is_executable").unwrap());
        let table_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='branch_events'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 1);
        let pinned: i64 = conn
            .query_row("SELECT pinned FROM snapshots WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pinned, 0);
    }
}
