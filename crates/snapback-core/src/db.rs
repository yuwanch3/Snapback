//! SQLite metadata store: projects, agent runs, snapshots, snapshot manifests.

use crate::CoreError;
use rusqlite::{params, Connection, OptionalExtension};
use snapback_protocol::{ProjectInfo, RunInfo, Snapshot, SnapshotFileEntry};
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
    created_at  INTEGER NOT NULL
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
    pinned           INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS snapshot_files (
    snapshot_id   INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    rel_path      TEXT NOT NULL,
    blob_hash     TEXT NOT NULL,
    size_bytes    INTEGER NOT NULL,
    is_executable INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (snapshot_id, rel_path)
);

CREATE INDEX IF NOT EXISTS idx_snapshots_project_time ON snapshots(project_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_agent_runs_project ON agent_runs(project_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_snapshot_files_hash ON snapshot_files(blob_hash);
CREATE INDEX IF NOT EXISTS idx_snapshots_run ON snapshots(run_id);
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

    /// Insert a project if missing and return its record.
    pub fn upsert_project(&self, root_path: &str, name: &str) -> Result<ProjectInfo, CoreError> {
        if let Some(existing) = self.get_project(root_path)? {
            return Ok(existing);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let created_at = now_ms();
        self.conn.execute(
            "INSERT INTO projects (id, name, root_path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, root_path, created_at],
        )?;
        self.get_project(root_path)?
            .ok_or_else(|| CoreError::Invalid("project gagal dibuat".into()))
    }

    pub fn get_project(&self, root_path: &str) -> Result<Option<ProjectInfo>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, root_path, created_at FROM projects WHERE root_path = ?1",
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
                "SELECT id, name, root_path, created_at FROM projects WHERE id = ?1",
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
        let mut stmt = self.conn.prepare(
            "SELECT id, name, root_path, created_at FROM projects ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], project_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            let mut p = row?;
            p.snapshot_count = self.snapshot_count(&p.id).unwrap_or(0);
            out.push(p);
        }
        Ok(out)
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
    ) -> Result<Snapshot, CoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO snapshots (project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
            params![
                project_id,
                run_id,
                created_at,
                source,
                label,
                summary,
                changed_count as i64,
                if is_safety_backup { 1 } else { 0 }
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
            files: files.to_vec(),
            changes: Vec::new(),
        })
    }

    pub fn get_snapshot(
        &self,
        project_id: &str,
        snapshot_id: i64,
    ) -> Result<Option<Snapshot>, CoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned
                 FROM snapshots WHERE project_id = ?1 AND id = ?2",
                params![project_id, snapshot_id],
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

    /// List snapshots newest-first. `limit == 0` means no limit.
    pub fn list_snapshots(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned
             FROM snapshots WHERE project_id = ?1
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
                "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned
                 FROM snapshots
                 WHERE project_id = ?1 AND (created_at < ?2 OR (created_at = ?2 AND id < ?3))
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
            "SELECT id, project_id, run_id, created_at, source, label, summary, changed_count, is_safety_backup, pinned
             FROM snapshots WHERE run_id = ?1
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
            "SELECT COUNT(*) FROM snapshots WHERE project_id = ?1",
            params![project_id],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as u64)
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
            "CREATE TABLE snapshots (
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
        assert!(table_has_column(&conn, "snapshot_files", "is_executable").unwrap());
        let pinned: i64 = conn
            .query_row("SELECT pinned FROM snapshots WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pinned, 0);
    }
}
