use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::comments::{CommentRow, CommentStatus, find_quote_anchor};
use crate::provenance::{ProvenanceInput, ProvenanceRecord, ProvenanceSource, ProvenanceSummary};
use crate::reality::RealityReport;
use crate::registry::read_file_bytes_contained;
use crate::render::MAX_RENDER_BYTES;
use crate::triage::{ReviewState, TriageLevel, normalize_tag};

const SCHEMA_VERSION: i32 = 6;
const MAX_TAGS_PER_FILE: usize = 16;

pub const DEFAULT_SIDEBAR_WIDTH: u32 = 260;
pub const MIN_SIDEBAR_WIDTH: u32 = 200;
pub const MAX_SIDEBAR_WIDTH: u32 = 420;
pub const DEFAULT_FONT_SIZE: u32 = 17;
pub const MIN_FONT_SIZE: u32 = 13;
pub const MAX_FONT_SIZE: u32 = 24;

pub const ALLOWED_EDITORS: &[&str] = &["default", "code", "cursor", "zed", "subl"];
pub const DEFAULT_SIDEBAR_STYLE: &str = "classic";
pub const ALLOWED_SIDEBAR_STYLES: &[&str] = &["classic", "combined"];
pub const DEFAULT_ROW_DENSITY: &str = "comfortable";
pub const ALLOWED_ROW_DENSITIES: &[&str] = &["comfortable", "compact"];
pub const DEFAULT_SORT_BY: &str = "date";
pub const ALLOWED_SORT_MODES: &[&str] = &["date", "name"];
pub const DEFAULT_DOC_FONT: &str = "serif";
pub const ALLOWED_DOC_FONTS: &[&str] = &["serif", "sans"];
pub const DEFAULT_LINE_WIDTH: u32 = 72;
pub const ALLOWED_LINE_WIDTHS: &[u32] = &[60, 72, 84];

fn default_sidebar_style() -> String {
    DEFAULT_SIDEBAR_STYLE.to_string()
}

fn default_row_density() -> String {
    DEFAULT_ROW_DENSITY.to_string()
}

fn default_sort_by() -> String {
    DEFAULT_SORT_BY.to_string()
}

fn default_doc_font() -> String {
    DEFAULT_DOC_FONT.to_string()
}

fn default_line_width() -> u32 {
    DEFAULT_LINE_WIDTH
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileStatus {
    Unread,
    Changed,
    Read,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: i64,
    pub name: String,
    pub initial_scan_completed: bool,
    pub muted: bool,
    pub unread_count: usize,
    pub changed_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone)]
pub struct ProjectRecord {
    pub id: i64,
    pub root: PathBuf,
    pub name: String,
    pub initial_scan_completed: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub rel_path: String,
    pub file_name: String,
    pub size: u64,
    pub modified_at: i64,
    pub status: FileStatus,
    pub missing: bool,
    pub diff_added: usize,
    pub diff_removed: usize,
    #[serde(default)]
    pub preview_text: String,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub triage_level: TriageLevel,
    #[serde(default)]
    pub triage_reason: Option<String>,
    #[serde(default)]
    pub triage_override: Option<TriageLevel>,
    #[serde(default)]
    pub review_state: ReviewState,
    #[serde(default)]
    pub stack_key: Option<String>,
    #[serde(default)]
    pub stack_rank: i32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub provenance: Option<ProvenanceSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub file_id: i64,
    pub project_id: i64,
    pub project_name: String,
    pub rel_path: String,
    pub file_name: String,
    pub status: FileStatus,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct IndexedFileTarget {
    pub id: i64,
    pub project_id: i64,
    pub project_root: PathBuf,
    pub canonical_path: PathBuf,
    pub rel_path: String,
}

#[derive(Debug, Clone)]
pub struct ExistingFileMeta {
    pub size: u64,
    pub mtime_secs: i64,
    pub mtime_nanos: u32,
    pub current_hash: String,
    pub missing: bool,
}

pub type PendingSearchDoc = (i64, PathBuf, String, String, PathBuf);

#[derive(Debug, Clone)]
pub struct ScannedEntry {
    pub canonical_path: PathBuf,
    pub rel_path: String,
    pub file_name: String,
    pub size: u64,
    pub mtime_secs: i64,
    pub mtime_nanos: u32,
    pub current_hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub total_seen: usize,
    pub added: usize,
    pub updated: usize,
    pub marked_missing: usize,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub sidebar_width: u32,
    pub font_size: u32,
    pub editor_command: String,
    #[serde(default)]
    pub auto_hide_sidebar: bool,
    #[serde(default = "default_sidebar_style")]
    pub sidebar_style: String,
    #[serde(default = "default_row_density")]
    pub row_density: String,
    #[serde(default = "default_true")]
    pub show_pane_navigator: bool,
    #[serde(default = "default_true")]
    pub same_text_size: bool,
    #[serde(default = "default_sort_by")]
    pub sort_by: String,
    #[serde(default = "default_doc_font")]
    pub doc_font: String,
    #[serde(default = "default_line_width")]
    pub line_width: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            font_size: DEFAULT_FONT_SIZE,
            editor_command: "default".to_string(),
            auto_hide_sidebar: false,
            sidebar_style: default_sidebar_style(),
            row_density: default_row_density(),
            show_pane_navigator: true,
            same_text_size: true,
            sort_by: default_sort_by(),
            doc_font: default_doc_font(),
            line_width: DEFAULT_LINE_WIDTH,
        }
    }
}

impl AppSettings {
    pub fn sanitized(mut self) -> Self {
        self.sidebar_width = self
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        self.font_size = self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if !ALLOWED_EDITORS.contains(&self.editor_command.as_str()) {
            self.editor_command = "default".to_string();
        }
        if !ALLOWED_SIDEBAR_STYLES.contains(&self.sidebar_style.as_str()) {
            self.sidebar_style = default_sidebar_style();
        }
        if !ALLOWED_ROW_DENSITIES.contains(&self.row_density.as_str()) {
            self.row_density = default_row_density();
        }
        if !ALLOWED_SORT_MODES.contains(&self.sort_by.as_str()) {
            self.sort_by = default_sort_by();
        }
        if !ALLOWED_DOC_FONTS.contains(&self.doc_font.as_str()) {
            self.doc_font = default_doc_font();
        }
        if !ALLOWED_LINE_WIDTHS.contains(&self.line_width) {
            self.line_width = DEFAULT_LINE_WIDTH;
        }
        self
    }
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.configure_and_migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.configure_and_migrate()?;
        Ok(db)
    }

    fn configure_and_migrate(&self) -> Result<(), CoreError> {
        self.conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        )?;

        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))?;

        if version < 1 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS projects (
                    id INTEGER PRIMARY KEY,
                    root TEXT NOT NULL UNIQUE,
                    name TEXT NOT NULL,
                    initial_scan_completed INTEGER NOT NULL DEFAULT 0,
                    muted INTEGER NOT NULL DEFAULT 0,
                    added_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS files (
                    id INTEGER PRIMARY KEY,
                    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                    path TEXT NOT NULL UNIQUE,
                    rel_path TEXT NOT NULL,
                    file_name TEXT NOT NULL,
                    size INTEGER NOT NULL,
                    mtime_secs INTEGER NOT NULL,
                    mtime_nanos INTEGER NOT NULL,
                    current_hash TEXT NOT NULL,
                    read_hash TEXT,
                    read_at INTEGER,
                    modified_at INTEGER NOT NULL,
                    missing INTEGER NOT NULL DEFAULT 0,
                    diff_added INTEGER NOT NULL DEFAULT 0,
                    diff_removed INTEGER NOT NULL DEFAULT 0,
                    archived INTEGER NOT NULL DEFAULT 0,
                    pinned INTEGER NOT NULL DEFAULT 0,
                    triage_level TEXT NOT NULL DEFAULT 'none'
                        CHECK (triage_level IN ('none', 'fyi', 'decision')),
                    triage_reason TEXT,
                    triage_override TEXT
                        CHECK (triage_override IN ('fyi', 'decision') OR triage_override IS NULL),
                    review_state TEXT NOT NULL DEFAULT 'none'
                        CHECK (review_state IN ('none', 'awaiting', 'approved', 'changes_requested')),
                    stack_key TEXT,
                    stack_rank INTEGER NOT NULL DEFAULT 0
                );

                CREATE INDEX IF NOT EXISTS idx_files_project_state
                    ON files(project_id, missing, read_hash, current_hash);
                CREATE INDEX IF NOT EXISTS idx_files_modified
                    ON files(missing, modified_at DESC);
                CREATE INDEX IF NOT EXISTS idx_files_triage
                    ON files(archived, pinned DESC, triage_level, modified_at DESC);
                CREATE INDEX IF NOT EXISTS idx_files_stack
                    ON files(project_id, stack_key);

                CREATE TABLE IF NOT EXISTS tags (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL UNIQUE
                );

                CREATE TABLE IF NOT EXISTS file_tags (
                    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                    PRIMARY KEY (file_id, tag_id)
                );

                CREATE TABLE IF NOT EXISTS file_provenance (
                    id INTEGER PRIMARY KEY,
                    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                    agent TEXT,
                    repo_name TEXT,
                    git_branch TEXT,
                    session_id TEXT,
                    prompt_summary TEXT,
                    source TEXT NOT NULL CHECK (source IN ('frontmatter', 'sidecar', 'cli', 'inferred')),
                    content_hash TEXT,
                    created_at INTEGER NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_provenance_file
                    ON file_provenance(file_id, created_at DESC, id DESC);

                CREATE TABLE IF NOT EXISTS reality_cache (
                    file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                    content_hash TEXT NOT NULL,
                    repo_stamp TEXT NOT NULL,
                    summary_json TEXT NOT NULL,
                    checked_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS snapshots (
                    file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                    content BLOB NOT NULL
                );

                CREATE TABLE IF NOT EXISTS comments (
                    id INTEGER PRIMARY KEY,
                    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                    quote TEXT NOT NULL,
                    heading TEXT,
                    line_start INTEGER,
                    line_end INTEGER,
                    body TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'open',
                    created_at INTEGER NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_comments_file
                    ON comments(file_id, status, id);

                CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
                    file_name,
                    rel_path,
                    content,
                    tokenize = 'unicode61'
                );

                PRAGMA user_version = 6;",
            )?;
            tx.commit()?;
        } else if version < SCHEMA_VERSION {
            let tx = self.conn.unchecked_transaction()?;
            if version < 2 {
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS snapshots (
                        file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                        content BLOB NOT NULL
                    );
                    ALTER TABLE files ADD COLUMN diff_added INTEGER NOT NULL DEFAULT 0;
                    ALTER TABLE files ADD COLUMN diff_removed INTEGER NOT NULL DEFAULT 0;
                    PRAGMA user_version = 2;",
                )?;
            }
            if version < 3 {
                tx.execute_batch(
                    "CREATE TABLE IF NOT EXISTS comments (
                        id INTEGER PRIMARY KEY,
                        file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                        quote TEXT NOT NULL,
                        heading TEXT,
                        line_start INTEGER,
                        line_end INTEGER,
                        body TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'open',
                        created_at INTEGER NOT NULL
                    );
                    CREATE INDEX IF NOT EXISTS idx_comments_file
                        ON comments(file_id, status, id);
                    PRAGMA user_version = 3;",
                )?;
            }
            if version < 4 {
                tx.execute_batch(
                    "CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
                        file_id UNINDEXED,
                        file_name,
                        rel_path,
                        content,
                        tokenize = 'unicode61'
                    );
                    PRAGMA user_version = 4;",
                )?;
            }
            if version < 5 {
                tx.execute_batch(
                    "DROP TABLE IF EXISTS search_index;
                    CREATE VIRTUAL TABLE search_index USING fts5(
                        file_name,
                        rel_path,
                        content,
                        tokenize = 'unicode61'
                    );
                    PRAGMA user_version = 5;",
                )?;
            }
            if version < 6 {
                tx.execute_batch(
                    "ALTER TABLE files ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
                    ALTER TABLE files ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
                    ALTER TABLE files ADD COLUMN triage_level TEXT NOT NULL DEFAULT 'none'
                        CHECK (triage_level IN ('none', 'fyi', 'decision'));
                    ALTER TABLE files ADD COLUMN triage_reason TEXT;
                    ALTER TABLE files ADD COLUMN triage_override TEXT
                        CHECK (triage_override IN ('fyi', 'decision') OR triage_override IS NULL);
                    ALTER TABLE files ADD COLUMN review_state TEXT NOT NULL DEFAULT 'none'
                        CHECK (review_state IN ('none', 'awaiting', 'approved', 'changes_requested'));
                    ALTER TABLE files ADD COLUMN stack_key TEXT;
                    ALTER TABLE files ADD COLUMN stack_rank INTEGER NOT NULL DEFAULT 0;

                    CREATE INDEX IF NOT EXISTS idx_files_triage
                        ON files(archived, pinned DESC, triage_level, modified_at DESC);
                    CREATE INDEX IF NOT EXISTS idx_files_stack
                        ON files(project_id, stack_key);

                    CREATE TABLE IF NOT EXISTS tags (
                        id INTEGER PRIMARY KEY,
                        name TEXT NOT NULL UNIQUE
                    );
                    CREATE TABLE IF NOT EXISTS file_tags (
                        file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                        tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                        PRIMARY KEY (file_id, tag_id)
                    );
                    CREATE TABLE IF NOT EXISTS file_provenance (
                        id INTEGER PRIMARY KEY,
                        file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
                        agent TEXT,
                        repo_name TEXT,
                        git_branch TEXT,
                        session_id TEXT,
                        prompt_summary TEXT,
                        source TEXT NOT NULL CHECK (source IN ('frontmatter', 'sidecar', 'cli', 'inferred')),
                        content_hash TEXT,
                        created_at INTEGER NOT NULL
                    );
                    CREATE INDEX IF NOT EXISTS idx_provenance_file
                        ON file_provenance(file_id, created_at DESC, id DESC);
                    CREATE TABLE IF NOT EXISTS reality_cache (
                        file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
                        content_hash TEXT NOT NULL,
                        repo_stamp TEXT NOT NULL,
                        summary_json TEXT NOT NULL,
                        checked_at INTEGER NOT NULL
                    );

                    PRAGMA user_version = 6;",
                )?;
            }
            tx.commit()?;
        }

        Ok(())
    }

    pub fn add_or_get_project(&self, root: &Path) -> Result<(ProjectRecord, bool), CoreError> {
        let canonical = std::fs::canonicalize(root)?;
        if !canonical.is_dir() {
            return Err(CoreError::NotAFile);
        }
        let root_str = canonical.to_string_lossy().into_owned();

        if let Some(existing) = self
            .conn
            .query_row(
                "SELECT id, root, name, initial_scan_completed, muted
                 FROM projects WHERE root = ?1",
                params![&root_str],
                |row| {
                    Ok(ProjectRecord {
                        id: row.get(0)?,
                        root: PathBuf::from(row.get::<_, String>(1)?),
                        name: row.get(2)?,
                        initial_scan_completed: row.get::<_, i64>(3)? != 0,
                        muted: row.get::<_, i64>(4)? != 0,
                    })
                },
            )
            .optional()?
        {
            return Ok((existing, false));
        }

        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Folder".to_string());
        let now = unix_now_secs();

        self.conn.execute(
            "INSERT INTO projects (root, name, initial_scan_completed, muted, added_at)
             VALUES (?1, ?2, 0, 0, ?3)",
            params![&root_str, &name, now],
        )?;
        let id = self.conn.last_insert_rowid();

        Ok((
            ProjectRecord {
                id,
                root: canonical,
                name,
                initial_scan_completed: false,
                muted: false,
            },
            true,
        ))
    }

    pub fn get_project(&self, project_id: i64) -> Result<Option<ProjectRecord>, CoreError> {
        self.conn
            .query_row(
                "SELECT id, root, name, initial_scan_completed, muted
                 FROM projects WHERE id = ?1",
                params![project_id],
                |row| {
                    Ok(ProjectRecord {
                        id: row.get(0)?,
                        root: PathBuf::from(row.get::<_, String>(1)?),
                        name: row.get(2)?,
                        initial_scan_completed: row.get::<_, i64>(3)? != 0,
                        muted: row.get::<_, i64>(4)? != 0,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_project_records(&self) -> Result<Vec<ProjectRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, root, name, initial_scan_completed, muted
             FROM projects ORDER BY lower(name) ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ProjectRecord {
                    id: row.get(0)?,
                    root: PathBuf::from(row.get::<_, String>(1)?),
                    name: row.get(2)?,
                    initial_scan_completed: row.get::<_, i64>(3)? != 0,
                    muted: row.get::<_, i64>(4)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                p.id,
                p.name,
                p.initial_scan_completed,
                p.muted,
                SUM(CASE WHEN f.id IS NOT NULL AND f.missing = 0 AND f.archived = 0 AND f.read_hash IS NULL THEN 1 ELSE 0 END),
                SUM(CASE WHEN f.id IS NOT NULL AND f.missing = 0 AND f.archived = 0 AND f.read_hash IS NOT NULL AND f.read_hash != f.current_hash THEN 1 ELSE 0 END),
                SUM(CASE WHEN f.id IS NOT NULL AND f.missing = 0 AND f.archived = 0 THEN 1 ELSE 0 END)
             FROM projects p
             LEFT JOIN files f ON f.project_id = p.id
             GROUP BY p.id
             ORDER BY lower(p.name) ASC, p.id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ProjectSummary {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    initial_scan_completed: row.get::<_, i64>(2)? != 0,
                    muted: row.get::<_, i64>(3)? != 0,
                    unread_count: nonneg_usize(row.get::<_, i64>(4)?),
                    changed_count: nonneg_usize(row.get::<_, i64>(5)?),
                    total_count: nonneg_usize(row.get::<_, i64>(6)?),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_project_muted(&self, project_id: i64, muted: bool) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE projects SET muted = ?1 WHERE id = ?2",
            params![i64::from(muted), project_id],
        )?;
        Ok(())
    }

    /// Removes a project and its indexed rows from SQLite only. Never modifies files on disk.
    pub fn remove_project(&self, project_id: i64) -> Result<(), CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM search_index WHERE rowid IN (SELECT id FROM files WHERE project_id = ?1)",
            params![project_id],
        )?;
        tx.execute("DELETE FROM projects WHERE id = ?1", params![project_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_file_ids_for_project(&self, project_id: i64) -> Result<Vec<i64>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM files WHERE project_id = ?1")?;
        let ids = stmt
            .query_map(params![project_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    pub fn find_existing_file_meta(
        &self,
        project_id: i64,
        canonical_path: &Path,
    ) -> Result<Option<ExistingFileMeta>, CoreError> {
        let path_str = canonical_path.to_string_lossy();
        self.conn
            .query_row(
                "SELECT size, mtime_secs, mtime_nanos, current_hash, missing
                 FROM files WHERE project_id = ?1 AND path = ?2",
                params![project_id, path_str],
                |row| {
                    Ok(ExistingFileMeta {
                        size: nonneg_u64(row.get::<_, i64>(0)?),
                        mtime_secs: row.get(1)?,
                        mtime_nanos: nonneg_u32(row.get::<_, i64>(2)?),
                        current_hash: row.get(3)?,
                        missing: row.get::<_, i64>(4)? != 0,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn existing_files_map(
        &self,
        project_id: i64,
    ) -> Result<HashMap<PathBuf, ExistingFileMeta>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT path, size, mtime_secs, mtime_nanos, current_hash, missing
             FROM files WHERE project_id = ?1",
        )?;
        let mut map = HashMap::new();
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                PathBuf::from(row.get::<_, String>(0)?),
                ExistingFileMeta {
                    size: nonneg_u64(row.get::<_, i64>(1)?),
                    mtime_secs: row.get(2)?,
                    mtime_nanos: nonneg_u32(row.get::<_, i64>(3)?),
                    current_hash: row.get(4)?,
                    missing: row.get::<_, i64>(5)? != 0,
                },
            ))
        })?;
        for pair in rows {
            let (path, meta) = pair?;
            map.insert(path, meta);
        }
        Ok(map)
    }

    /// Applies an entire project scan inside a single SQLite transaction.
    /// When `mark_all_read` is true (initial scan), every discovered file gets `read_hash = current_hash`.
    pub fn apply_scan_batch(
        &mut self,
        project_id: i64,
        entries: &[ScannedEntry],
        mark_all_read: bool,
        reconcile_missing: bool,
        finish_initial_scan: bool,
    ) -> Result<ScanStats, CoreError> {
        let existing = self.existing_files_map(project_id)?;
        let project_root = self.get_project(project_id)?.map(|p| p.root);
        let (stats, changed_for_diff) = self.apply_scan_batch_with_existing(
            project_id,
            &existing,
            entries,
            mark_all_read,
            reconcile_missing,
            finish_initial_scan,
        )?;

        if let Some(root) = project_root {
            for changed_path in changed_for_diff {
                if let Ok(Some(file_id)) = self.find_file_id_by_path(project_id, &changed_path)
                    && let Ok(Some(snapshot)) = self.get_snapshot(file_id)
                    && let Ok(Some((_, current_bytes))) = read_file_bytes_contained(
                        &changed_path,
                        Some(&root),
                        true,
                        MAX_RENDER_BYTES as u64,
                    )
                {
                    let (added, removed) = crate::diff::diff_stats(&snapshot, &current_bytes);
                    let _ = self.set_file_diff_counts(file_id, added, removed);
                }
            }
        }

        Ok(stats)
    }

    /// Reuses a caller-supplied `existing` map (avoiding a redundant table read) and returns
    /// paths whose content changed so callers can compute `diff_stats` outside any DB lock.
    pub fn apply_scan_batch_with_existing(
        &mut self,
        project_id: i64,
        existing: &HashMap<PathBuf, ExistingFileMeta>,
        entries: &[ScannedEntry],
        mark_all_read: bool,
        reconcile_missing: bool,
        finish_initial_scan: bool,
    ) -> Result<(ScanStats, Vec<PathBuf>), CoreError> {
        let now = unix_now_secs();
        let mut stats = ScanStats {
            total_seen: entries.len(),
            ..ScanStats::default()
        };

        let tx = self.conn.transaction()?;
        let mut seen_paths = std::collections::HashSet::with_capacity(entries.len());
        let mut changed_for_diff: Vec<PathBuf> = Vec::new();

        {
            let mut insert_stmt = tx.prepare_cached(
                "INSERT INTO files (
                    project_id, path, rel_path, file_name,
                    size, mtime_secs, mtime_nanos, current_hash,
                    read_hash, read_at, modified_at, missing
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)",
            )?;
            let mut update_stmt = tx.prepare_cached(
                "UPDATE files SET
                    rel_path = ?1,
                    file_name = ?2,
                    size = ?3,
                    mtime_secs = ?4,
                    mtime_nanos = ?5,
                    current_hash = ?6,
                    read_hash = CASE WHEN ?7 = 1 THEN ?6 ELSE read_hash END,
                    read_at = CASE WHEN ?7 = 1 THEN ?8 ELSE read_at END,
                    modified_at = ?9,
                    missing = 0
                 WHERE path = ?10 AND project_id = ?11",
            )?;

            for entry in entries {
                seen_paths.insert(&entry.canonical_path);
                let path_str = entry.canonical_path.to_string_lossy();
                let read_hash = if mark_all_read {
                    Some(entry.current_hash.as_str())
                } else {
                    None
                };
                let read_at = if mark_all_read { Some(now) } else { None };

                match existing.get(&entry.canonical_path) {
                    None => {
                        insert_stmt.execute(params![
                            project_id,
                            path_str,
                            &entry.rel_path,
                            &entry.file_name,
                            entry.size as i64,
                            entry.mtime_secs,
                            i64::from(entry.mtime_nanos),
                            &entry.current_hash,
                            read_hash,
                            read_at,
                            entry.mtime_secs,
                        ])?;
                        stats.added += 1;
                    }
                    Some(prev) => {
                        let meta_changed = prev.missing
                            || prev.size != entry.size
                            || prev.mtime_secs != entry.mtime_secs
                            || prev.mtime_nanos != entry.mtime_nanos
                            || prev.current_hash != entry.current_hash;
                        if meta_changed || mark_all_read {
                            update_stmt.execute(params![
                                &entry.rel_path,
                                &entry.file_name,
                                entry.size as i64,
                                entry.mtime_secs,
                                i64::from(entry.mtime_nanos),
                                &entry.current_hash,
                                i64::from(mark_all_read),
                                now,
                                entry.mtime_secs,
                                path_str,
                                project_id,
                            ])?;
                            if prev.current_hash != entry.current_hash || prev.missing {
                                stats.updated += 1;
                                if !mark_all_read && prev.current_hash != entry.current_hash {
                                    changed_for_diff.push(entry.canonical_path.clone());
                                }
                            }
                        }
                    }
                }
            }
        }

        if reconcile_missing {
            let mut mark_missing_stmt = tx.prepare_cached(
                "UPDATE files SET missing = 1 WHERE project_id = ?1 AND path = ?2 AND missing = 0",
            )?;
            let mut delete_search_stmt =
                tx.prepare_cached("DELETE FROM search_index WHERE rowid = (SELECT id FROM files WHERE project_id = ?1 AND path = ?2)")?;
            for (path, meta) in existing {
                if !meta.missing && !seen_paths.contains(path) {
                    let path_str = path.to_string_lossy();
                    let changed = mark_missing_stmt.execute(params![project_id, path_str])?;
                    if changed > 0 {
                        let _ = delete_search_stmt.execute(params![project_id, path_str]);
                    }
                    stats.marked_missing += changed;
                }
            }
        }

        if finish_initial_scan {
            tx.execute(
                "UPDATE projects SET initial_scan_completed = 1 WHERE id = ?1",
                params![project_id],
            )?;
        }

        tx.commit()?;
        Ok((stats, changed_for_diff))
    }

    pub fn upsert_watched_file(
        &self,
        project_id: i64,
        entry: &ScannedEntry,
        mark_read_if_new: bool,
    ) -> Result<(i64, bool), CoreError> {
        let now = unix_now_secs();
        let path_str = entry.canonical_path.to_string_lossy();
        let existing: Option<(i64, String, Option<String>, i64)> = self
            .conn
            .query_row(
                "SELECT id, current_hash, read_hash, missing FROM files WHERE path = ?1 AND project_id = ?2",
                params![path_str, project_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;

        match existing {
            None => {
                let read_hash = if mark_read_if_new {
                    Some(entry.current_hash.as_str())
                } else {
                    None
                };
                let read_at = if mark_read_if_new { Some(now) } else { None };
                self.conn.execute(
                    "INSERT INTO files (
                        project_id, path, rel_path, file_name,
                        size, mtime_secs, mtime_nanos, current_hash,
                        read_hash, read_at, modified_at, missing, diff_added, diff_removed
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0, 0)",
                    params![
                        project_id,
                        path_str,
                        &entry.rel_path,
                        &entry.file_name,
                        entry.size as i64,
                        entry.mtime_secs,
                        i64::from(entry.mtime_nanos),
                        &entry.current_hash,
                        read_hash,
                        read_at,
                        entry.mtime_secs,
                    ],
                )?;
                Ok((self.conn.last_insert_rowid(), true))
            }
            Some((id, old_hash, read_hash, old_missing)) => {
                let changed = old_hash != entry.current_hash || old_missing != 0;
                let reset_diff = read_hash.as_deref() == Some(entry.current_hash.as_str());
                self.conn.execute(
                    "UPDATE files SET
                        rel_path = ?1,
                        file_name = ?2,
                        size = ?3,
                        mtime_secs = ?4,
                        mtime_nanos = ?5,
                        current_hash = ?6,
                        modified_at = ?7,
                        missing = 0,
                        diff_added = CASE WHEN ?8 = 1 THEN 0 ELSE diff_added END,
                        diff_removed = CASE WHEN ?8 = 1 THEN 0 ELSE diff_removed END
                     WHERE id = ?9",
                    params![
                        &entry.rel_path,
                        &entry.file_name,
                        entry.size as i64,
                        entry.mtime_secs,
                        i64::from(entry.mtime_nanos),
                        &entry.current_hash,
                        entry.mtime_secs,
                        i64::from(reset_diff),
                        id,
                    ],
                )?;
                Ok((id, changed))
            }
        }
    }

    pub fn get_snapshot(&self, file_id: i64) -> Result<Option<Vec<u8>>, CoreError> {
        self.conn
            .query_row(
                "SELECT content FROM snapshots WHERE file_id = ?1",
                params![file_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn save_snapshot(&self, file_id: i64, content: &[u8]) -> Result<(), CoreError> {
        if content.len() > MAX_RENDER_BYTES {
            self.conn
                .execute("DELETE FROM snapshots WHERE file_id = ?1", params![file_id])?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO snapshots (file_id, content) VALUES (?1, ?2)
             ON CONFLICT(file_id) DO UPDATE SET content = excluded.content",
            params![file_id, content],
        )?;
        Ok(())
    }

    pub fn set_file_diff_counts(
        &self,
        file_id: i64,
        added: usize,
        removed: usize,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET diff_added = ?1, diff_removed = ?2 WHERE id = ?3",
            params![added as i64, removed as i64, file_id],
        )?;
        Ok(())
    }

    pub fn mark_read_with_snapshot(
        &self,
        file_id: i64,
        snapshot: Option<&[u8]>,
    ) -> Result<(), CoreError> {
        let now = unix_now_secs();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE files SET read_hash = current_hash, read_at = ?1, diff_added = 0, diff_removed = 0
             WHERE id = ?2",
            params![now, file_id],
        )?;
        if let Some(bytes) = snapshot {
            if bytes.len() <= MAX_RENDER_BYTES {
                tx.execute(
                    "INSERT INTO snapshots (file_id, content) VALUES (?1, ?2)
                     ON CONFLICT(file_id) DO UPDATE SET content = excluded.content",
                    params![file_id, bytes],
                )?;
            } else {
                tx.execute("DELETE FROM snapshots WHERE file_id = ?1", params![file_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_snapshot(&self, file_id: i64) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM snapshots WHERE file_id = ?1", params![file_id])?;
        Ok(())
    }

    pub fn mark_path_missing(
        &self,
        project_id: i64,
        canonical_path: &Path,
    ) -> Result<bool, CoreError> {
        let path_str = canonical_path.to_string_lossy();
        let id = self.find_file_id_by_path(project_id, canonical_path)?;
        let updated = self.conn.execute(
            "UPDATE files SET missing = 1 WHERE project_id = ?1 AND path = ?2 AND missing = 0",
            params![project_id, path_str],
        )?;
        if updated > 0
            && let Some(fid) = id
        {
            let _ = self
                .conn
                .execute("DELETE FROM search_index WHERE rowid = ?1", params![fid]);
        }
        Ok(updated > 0)
    }

    pub fn upsert_search_doc(
        &self,
        file_id: i64,
        file_name: &str,
        rel_path: &str,
        content: &str,
    ) -> Result<(), CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM search_index WHERE rowid = ?1",
            params![file_id],
        )?;
        tx.execute(
            "INSERT INTO search_index (rowid, file_name, rel_path, content)
             VALUES (?1, ?2, ?3, ?4)",
            params![file_id, file_name, rel_path, content],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Returns metadata for non-missing files in `project_id` not yet present in `search_index`,
    /// so callers can read file contents off-lock with containment checks before calling
    /// `upsert_search_docs_batch`.
    pub fn pending_search_docs(&self, project_id: i64) -> Result<Vec<PendingSearchDoc>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, p.root, f.file_name, f.rel_path, f.path
             FROM files f
             JOIN projects p ON p.id = f.project_id
             WHERE f.project_id = ?1
               AND f.missing = 0
               AND NOT EXISTS (
                   SELECT 1 FROM search_index s WHERE s.rowid = f.id
               )",
        )?;
        let docs = stmt
            .query_map(params![project_id], |row| {
                Ok((
                    row.get(0)?,
                    PathBuf::from(row.get::<_, String>(1)?),
                    row.get(2)?,
                    row.get(3)?,
                    PathBuf::from(row.get::<_, String>(4)?),
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(docs)
    }

    /// Bulk-inserts pre-read `(file_id, file_name, rel_path, content)` rows in one transaction.
    pub fn upsert_search_docs_batch(
        &self,
        docs: &[(i64, String, String, String)],
    ) -> Result<usize, CoreError> {
        if docs.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut indexed = 0usize;
        {
            let mut del = tx.prepare_cached("DELETE FROM search_index WHERE rowid = ?1")?;
            let mut insert = tx.prepare_cached(
                "INSERT INTO search_index (rowid, file_name, rel_path, content)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for (fid, file_name, rel_path, content) in docs {
                let _ = del.execute(params![fid]);
                insert.execute(params![fid, file_name, rel_path, content])?;
                indexed += 1;
            }
        }
        tx.commit()?;
        Ok(indexed)
    }

    /// Indexes any non-missing files in `project_id` not yet present in `search_index`,
    /// enforcing project-root containment and Markdown extension checks.
    pub fn backfill_search_for_project(&self, project_id: i64) -> Result<usize, CoreError> {
        let missing_docs = self.pending_search_docs(project_id)?;
        if missing_docs.is_empty() {
            return Ok(0);
        }
        let mut batch = Vec::with_capacity(missing_docs.len());
        for (fid, project_root, file_name, rel_path, path) in missing_docs {
            let content = read_file_bytes_contained(
                &path,
                Some(&project_root),
                true,
                MAX_RENDER_BYTES as u64,
            )
            .ok()
            .flatten()
            .map(|(_, b)| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
            batch.push((fid, file_name, rel_path, content));
        }
        self.upsert_search_docs_batch(&batch)
    }

    /// Full-text search across indexed filenames, paths, and file contents in non-muted projects.
    /// Returns recent non-missing files when `query` is empty/whitespace.
    pub fn search_files(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, CoreError> {
        let limit_i64 = limit.clamp(1, 100) as i64;
        let Some(fts_query) = sanitize_fts_query(query) else {
            let mut stmt = self.conn.prepare(
                "SELECT f.id, f.project_id, p.name, f.rel_path, f.file_name, f.read_hash, f.current_hash
                 FROM files f
                 JOIN projects p ON p.id = f.project_id
                 WHERE f.missing = 0 AND p.muted = 0
                 ORDER BY f.modified_at DESC, f.id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt
                .query_map(params![limit_i64], |row| {
                    let read_hash: Option<String> = row.get(5)?;
                    let current_hash: String = row.get(6)?;
                    Ok(SearchHit {
                        file_id: row.get(0)?,
                        project_id: row.get(1)?,
                        project_name: row.get(2)?,
                        rel_path: row.get(3)?,
                        file_name: row.get(4)?,
                        status: status_from_hashes(read_hash.as_deref(), &current_hash),
                        snippet: String::new(),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(rows);
        };

        let mut stmt = self.conn.prepare(
            "SELECT
                f.id, f.project_id, p.name, f.rel_path, f.file_name,
                f.read_hash, f.current_hash,
                snippet(search_index, 2, '', '', '…', 14)
             FROM search_index
             JOIN files f ON f.id = search_index.rowid
             JOIN projects p ON p.id = f.project_id
             WHERE search_index MATCH ?1 AND f.missing = 0 AND p.muted = 0
             ORDER BY bm25(search_index, 6.0, 3.0, 1.0), f.modified_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![fts_query, limit_i64], |row| {
                let read_hash: Option<String> = row.get(5)?;
                let current_hash: String = row.get(6)?;
                Ok(SearchHit {
                    file_id: row.get(0)?,
                    project_id: row.get(1)?,
                    project_name: row.get(2)?,
                    rel_path: row.get(3)?,
                    file_name: row.get(4)?,
                    status: status_from_hashes(read_hash.as_deref(), &current_hash),
                    snippet: row.get::<_, String>(7)?.replace('\n', " "),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn current_sort_by(&self) -> String {
        self.get_raw_setting("sort_by")
            .ok()
            .flatten()
            .filter(|v| ALLOWED_SORT_MODES.contains(&v.as_str()))
            .unwrap_or_else(default_sort_by)
    }

    pub fn list_all_files(&self) -> Result<Vec<FileRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                f.id, f.project_id, p.name, f.rel_path, f.file_name,
                f.size, f.modified_at, f.read_hash, f.current_hash, f.missing,
                f.diff_added, f.diff_removed, substr(COALESCE(si.content, ''), 1, 512),
                f.archived, f.pinned, f.triage_level, f.triage_reason, f.triage_override,
                f.review_state, f.stack_key, f.stack_rank
             FROM files f
             JOIN projects p ON p.id = f.project_id
             LEFT JOIN search_index si ON si.rowid = f.id
             WHERE f.missing = 0
             ORDER BY f.pinned DESC, f.modified_at DESC, f.id DESC",
        )?;
        let mut rows = stmt
            .query_map([], map_file_row)?
            .collect::<Result<Vec<_>, _>>()?;
        self.hydrate_file_rows(&mut rows)?;
        sort_file_rows(&mut rows, &self.current_sort_by());
        Ok(rows)
    }

    pub fn list_inbox(&self) -> Result<Vec<FileRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                f.id, f.project_id, p.name, f.rel_path, f.file_name,
                f.size, f.modified_at, f.read_hash, f.current_hash, f.missing,
                f.diff_added, f.diff_removed, substr(COALESCE(si.content, ''), 1, 512),
                f.archived, f.pinned, f.triage_level, f.triage_reason, f.triage_override,
                f.review_state, f.stack_key, f.stack_rank
             FROM files f
             JOIN projects p ON p.id = f.project_id
             LEFT JOIN search_index si ON si.rowid = f.id
             WHERE f.missing = 0
               AND p.muted = 0
               AND f.archived = 0
               AND (f.read_hash IS NULL OR f.read_hash != f.current_hash OR f.pinned = 1)
             ORDER BY f.pinned DESC, f.modified_at DESC, f.id DESC",
        )?;
        let mut rows = stmt
            .query_map([], map_file_row)?
            .collect::<Result<Vec<_>, _>>()?;
        self.hydrate_file_rows(&mut rows)?;
        sort_file_rows(&mut rows, &self.current_sort_by());
        Ok(rows)
    }

    pub fn list_project_files(&self, project_id: i64) -> Result<Vec<FileRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                f.id, f.project_id, p.name, f.rel_path, f.file_name,
                f.size, f.modified_at, f.read_hash, f.current_hash, f.missing,
                f.diff_added, f.diff_removed, substr(COALESCE(si.content, ''), 1, 512),
                f.archived, f.pinned, f.triage_level, f.triage_reason, f.triage_override,
                f.review_state, f.stack_key, f.stack_rank
             FROM files f
             JOIN projects p ON p.id = f.project_id
             LEFT JOIN search_index si ON si.rowid = f.id
             WHERE f.project_id = ?1 AND f.missing = 0
             ORDER BY
               f.pinned DESC,
               CASE
                 WHEN f.read_hash IS NULL THEN 0
                 WHEN f.read_hash != f.current_hash THEN 1
                 ELSE 2
               END ASC,
               f.modified_at DESC,
               lower(f.rel_path) ASC",
        )?;
        let mut rows = stmt
            .query_map(params![project_id], map_file_row)?
            .collect::<Result<Vec<_>, _>>()?;
        self.hydrate_file_rows(&mut rows)?;
        sort_file_rows(&mut rows, &self.current_sort_by());
        Ok(rows)
    }

    /// Batch-loads tags and latest provenance for `rows` in two constant queries (zero N+1).
    fn hydrate_file_rows(&self, rows: &mut [FileRow]) -> Result<(), CoreError> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut tags_map: HashMap<i64, Vec<String>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT ft.file_id, t.name
                 FROM file_tags ft
                 JOIN tags t ON t.id = ft.tag_id
                 ORDER BY t.name ASC",
            )?;
            let iter = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for item in iter {
                let (fid, name) = item?;
                tags_map.entry(fid).or_default().push(name);
            }
        }

        let mut prov_map: HashMap<i64, ProvenanceSummary> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT fp.file_id, fp.agent, fp.git_branch, fp.session_id
                 FROM file_provenance fp
                 INNER JOIN (
                     SELECT file_id, MAX(id) AS max_id
                     FROM file_provenance
                     GROUP BY file_id
                 ) latest ON latest.max_id = fp.id",
            )?;
            let iter = stmt.query_map([], |row| {
                let session: Option<String> = row.get(3)?;
                let session_short = session
                    .as_deref()
                    .map(|s| s.chars().take(8).collect::<String>())
                    .filter(|s| !s.is_empty());
                Ok((
                    row.get::<_, i64>(0)?,
                    ProvenanceSummary {
                        agent: row.get(1)?,
                        git_branch: row.get(2)?,
                        session_short,
                    },
                ))
            })?;
            for item in iter {
                let (fid, summary) = item?;
                prov_map.insert(fid, summary);
            }
        }

        for row in rows.iter_mut() {
            if let Some(tags) = tags_map.remove(&row.id) {
                row.tags = tags;
            }
            if let Some(prov) = prov_map.remove(&row.id) {
                row.provenance = Some(prov);
            }
        }
        Ok(())
    }

    pub fn get_file_target(&self, file_id: i64) -> Result<Option<IndexedFileTarget>, CoreError> {
        self.conn
            .query_row(
                "SELECT f.id, f.project_id, p.root, f.path, f.rel_path
                 FROM files f
                 JOIN projects p ON p.id = f.project_id
                 WHERE f.id = ?1",
                params![file_id],
                |row| {
                    Ok(IndexedFileTarget {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        project_root: PathBuf::from(row.get::<_, String>(2)?),
                        canonical_path: PathBuf::from(row.get::<_, String>(3)?),
                        rel_path: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn is_file_clean(&self, file_id: i64) -> Result<bool, CoreError> {
        let clean: Option<i64> = self
            .conn
            .query_row(
                "SELECT CASE WHEN read_hash IS NOT NULL AND read_hash = current_hash THEN 1 ELSE 0 END
                 FROM files WHERE id = ?1",
                params![file_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(clean == Some(1))
    }

    pub fn list_all_indexed_targets(&self) -> Result<Vec<(IndexedFileTarget, bool)>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.project_id, p.root, f.path, f.rel_path,
                    CASE WHEN f.read_hash IS NOT NULL AND f.read_hash = f.current_hash THEN 1 ELSE 0 END
             FROM files f
             JOIN projects p ON p.id = f.project_id
             WHERE f.missing = 0",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let target = IndexedFileTarget {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    project_root: PathBuf::from(row.get::<_, String>(2)?),
                    canonical_path: PathBuf::from(row.get::<_, String>(3)?),
                    rel_path: row.get(4)?,
                };
                let is_clean = row.get::<_, i64>(5)? != 0;
                Ok((target, is_clean))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn find_file_id_by_path(
        &self,
        project_id: i64,
        canonical_path: &Path,
    ) -> Result<Option<i64>, CoreError> {
        let path_str = canonical_path.to_string_lossy();
        self.conn
            .query_row(
                "SELECT id FROM files WHERE project_id = ?1 AND path = ?2",
                params![project_id, path_str],
                |row| row.get(0),
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn mark_read(&self, file_id: i64) -> Result<(), CoreError> {
        self.mark_read_with_snapshot(file_id, None)
    }

    pub fn mark_unread(&self, file_id: i64) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET read_hash = NULL, read_at = NULL WHERE id = ?1",
            params![file_id],
        )?;
        Ok(())
    }

    pub fn mark_all_read(&self, project_id: Option<i64>) -> Result<(), CoreError> {
        let now = unix_now_secs();
        match project_id {
            Some(pid) => {
                self.conn.execute(
                    "UPDATE files SET read_hash = current_hash, read_at = ?1, diff_added = 0, diff_removed = 0
                     WHERE project_id = ?2 AND missing = 0
                       AND (read_hash IS NULL OR read_hash != current_hash)",
                    params![now, pid],
                )?;
            }
            None => {
                self.conn.execute(
                    "UPDATE files SET read_hash = current_hash, read_at = ?1, diff_added = 0, diff_removed = 0
                     WHERE missing = 0
                       AND (read_hash IS NULL OR read_hash != current_hash)",
                    params![now],
                )?;
            }
        }
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        let mut settings = AppSettings::default();
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for pair in rows {
            let (key, value) = pair?;
            match key.as_str() {
                "sidebar_width" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.sidebar_width = v;
                    }
                }
                "font_size" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.font_size = v;
                    }
                }
                "editor_command" => {
                    settings.editor_command = value;
                }
                "auto_hide_sidebar" => {
                    settings.auto_hide_sidebar = matches!(value.as_str(), "true" | "1");
                }
                "sidebar_style" => {
                    settings.sidebar_style = value;
                }
                "row_density" => {
                    settings.row_density = value;
                }
                "show_pane_navigator" => {
                    settings.show_pane_navigator = !matches!(value.as_str(), "false" | "0");
                }
                "same_text_size" => {
                    settings.same_text_size = !matches!(value.as_str(), "false" | "0");
                }
                "sort_by" => {
                    settings.sort_by = value;
                }
                "doc_font" => {
                    settings.doc_font = value;
                }
                "line_width" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.line_width = v;
                    }
                }
                _ => {}
            }
        }
        Ok(settings.sanitized())
    }

    pub fn update_settings(&self, settings: &AppSettings) -> Result<AppSettings, CoreError> {
        let clean = settings.clone().sanitized();
        let tx = self.conn.unchecked_transaction()?;
        let mut stmt = tx.prepare_cached(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        stmt.execute(params!["sidebar_width", clean.sidebar_width.to_string()])?;
        stmt.execute(params!["font_size", clean.font_size.to_string()])?;
        stmt.execute(params!["editor_command", &clean.editor_command])?;
        stmt.execute(params![
            "auto_hide_sidebar",
            if clean.auto_hide_sidebar {
                "true"
            } else {
                "false"
            }
        ])?;
        stmt.execute(params!["sidebar_style", &clean.sidebar_style])?;
        stmt.execute(params!["row_density", &clean.row_density])?;
        stmt.execute(params![
            "show_pane_navigator",
            if clean.show_pane_navigator {
                "true"
            } else {
                "false"
            }
        ])?;
        stmt.execute(params![
            "same_text_size",
            if clean.same_text_size {
                "true"
            } else {
                "false"
            }
        ])?;
        stmt.execute(params!["sort_by", &clean.sort_by])?;
        stmt.execute(params!["doc_font", &clean.doc_font])?;
        stmt.execute(params!["line_width", clean.line_width.to_string()])?;
        drop(stmt);
        tx.commit()?;
        Ok(clean)
    }

    /// Returns total unread + changed count across non-muted, non-missing files (for Dock badge).
    pub fn inbox_count(&self) -> Result<i64, CoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*)
             FROM files f
             JOIN projects p ON p.id = f.project_id
             WHERE f.missing = 0
               AND p.muted = 0
               AND (f.read_hash IS NULL OR f.read_hash != f.current_hash)",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn get_raw_setting(&self, key: &str) -> Result<Option<String>, CoreError> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn set_raw_setting(&self, key: &str, value: &str) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn list_comments(&self, file_id: i64) -> Result<Vec<CommentRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, file_id, quote, heading, line_start, line_end, body, status, created_at
             FROM comments
             WHERE file_id = ?1
             ORDER BY COALESCE(line_start, 999999999) ASC, id ASC",
        )?;
        let rows = stmt
            .query_map(params![file_id], |row| {
                Ok(CommentRow {
                    id: row.get(0)?,
                    file_id: row.get(1)?,
                    quote: row.get(2)?,
                    heading: row.get(3)?,
                    line_start: row.get::<_, Option<i64>>(4)?.map(nonneg_usize),
                    line_end: row.get::<_, Option<i64>>(5)?.map(nonneg_usize),
                    body: row.get(6)?,
                    status: CommentStatus::parse(&row.get::<_, String>(7)?),
                    created_at: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_comment(
        &self,
        file_id: i64,
        quote: &str,
        heading: Option<&str>,
        line_start: Option<usize>,
        line_end: Option<usize>,
        body: &str,
    ) -> Result<CommentRow, CoreError> {
        let now = unix_now_secs();
        let trimmed_quote = quote.trim();
        let trimmed_body = body.trim();
        self.conn.execute(
            "INSERT INTO comments (file_id, quote, heading, line_start, line_end, body, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7)",
            params![
                file_id,
                trimmed_quote,
                heading,
                line_start.map(|v| v as i64),
                line_end.map(|v| v as i64),
                trimmed_body,
                now,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(CommentRow {
            id,
            file_id,
            quote: trimmed_quote.to_string(),
            heading: heading.map(ToString::to_string),
            line_start,
            line_end,
            body: trimmed_body.to_string(),
            status: CommentStatus::Open,
            created_at: now,
        })
    }

    pub fn set_comment_status(
        &self,
        comment_id: i64,
        status: CommentStatus,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE comments SET status = ?1 WHERE id = ?2",
            params![status.as_str(), comment_id],
        )?;
        Ok(())
    }

    pub fn delete_comment(&self, comment_id: i64) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM comments WHERE id = ?1", params![comment_id])?;
        Ok(())
    }

    /// Re-anchors open/outdated comments against `source`. Missing quotes become `outdated`
    /// (kept, never deleted); reappearing quotes return to `open`. Resolved stays resolved.
    pub fn reanchor_comments(&self, file_id: i64, source: &str) -> Result<usize, CoreError> {
        let comments = self.list_comments(file_id)?;
        let mut updated = 0usize;
        for comment in comments {
            if comment.status == CommentStatus::Resolved {
                continue;
            }
            match find_quote_anchor(source, &comment.quote) {
                Some(anchor) => {
                    let changed = comment.status != CommentStatus::Open
                        || comment.line_start != Some(anchor.line_start)
                        || comment.line_end != Some(anchor.line_end)
                        || comment.heading != anchor.heading;
                    if changed {
                        self.conn.execute(
                            "UPDATE comments
                             SET status = 'open', line_start = ?1, line_end = ?2, heading = ?3
                             WHERE id = ?4",
                            params![
                                anchor.line_start as i64,
                                anchor.line_end as i64,
                                anchor.heading.as_deref(),
                                comment.id
                            ],
                        )?;
                        updated += 1;
                    }
                }
                None => {
                    if comment.status != CommentStatus::Outdated {
                        self.conn.execute(
                            "UPDATE comments SET status = 'outdated' WHERE id = ?1",
                            params![comment.id],
                        )?;
                        updated += 1;
                    }
                }
            }
        }
        Ok(updated)
    }

    pub fn set_file_archived(&self, file_id: i64, archived: bool) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET archived = ?1 WHERE id = ?2",
            params![i64::from(archived), file_id],
        )?;
        Ok(())
    }

    pub fn set_file_pinned(&self, file_id: i64, pinned: bool) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET pinned = ?1 WHERE id = ?2",
            params![i64::from(pinned), file_id],
        )?;
        Ok(())
    }

    pub fn set_file_triage_auto(
        &self,
        file_id: i64,
        level: TriageLevel,
        reason: Option<&str>,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET triage_level = ?1, triage_reason = ?2 WHERE id = ?3",
            params![level.as_db(), reason, file_id],
        )?;
        Ok(())
    }

    pub fn set_file_triage_override(
        &self,
        file_id: i64,
        override_level: Option<TriageLevel>,
    ) -> Result<(), CoreError> {
        let val = override_level.and_then(|l| match l {
            TriageLevel::None => None,
            other => Some(other.as_db()),
        });
        self.conn.execute(
            "UPDATE files SET triage_override = ?1 WHERE id = ?2",
            params![val, file_id],
        )?;
        Ok(())
    }

    pub fn set_file_review_state(&self, file_id: i64, state: ReviewState) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE files SET review_state = ?1 WHERE id = ?2",
            params![state.as_db(), file_id],
        )?;
        Ok(())
    }

    pub fn list_project_file_rel_paths(
        &self,
        project_id: i64,
    ) -> Result<Vec<(i64, String)>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, rel_path FROM files WHERE project_id = ?1 AND missing = 0")?;
        let rows = stmt
            .query_map(params![project_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_file_stack_batch(
        &self,
        updates: &[(i64, Option<String>, i32)],
    ) -> Result<(), CoreError> {
        if updates.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx
                .prepare_cached("UPDATE files SET stack_key = ?1, stack_rank = ?2 WHERE id = ?3")?;
            for (file_id, key, rank) in updates {
                stmt.execute(params![key.as_deref(), *rank, file_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_file_tags(
        &self,
        file_id: i64,
        raw_tags: &[String],
    ) -> Result<Vec<String>, CoreError> {
        let mut clean = Vec::new();
        for raw in raw_tags {
            if let Some(norm) = normalize_tag(raw)
                && !clean.contains(&norm)
            {
                clean.push(norm);
                if clean.len() >= MAX_TAGS_PER_FILE {
                    break;
                }
            }
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM file_tags WHERE file_id = ?1", params![file_id])?;
        for name in &clean {
            tx.execute(
                "INSERT INTO tags (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
                params![name],
            )?;
            let tag_id: i64 =
                tx.query_row("SELECT id FROM tags WHERE name = ?1", params![name], |r| {
                    r.get(0)
                })?;
            tx.execute(
                "INSERT OR IGNORE INTO file_tags (file_id, tag_id) VALUES (?1, ?2)",
                params![file_id, tag_id],
            )?;
        }
        tx.execute(
            "DELETE FROM tags WHERE NOT EXISTS (SELECT 1 FROM file_tags ft WHERE ft.tag_id = tags.id)",
            [],
        )?;
        tx.commit()?;
        Ok(clean)
    }

    pub fn list_all_tags(&self) -> Result<Vec<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT name FROM tags ORDER BY name ASC")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn upsert_provenance(
        &self,
        file_id: i64,
        input: &ProvenanceInput,
        content_hash: Option<&str>,
    ) -> Result<bool, CoreError> {
        if input.agent.is_none()
            && input.repo_name.is_none()
            && input.git_branch.is_none()
            && input.session_id.is_none()
            && input.prompt_summary.is_none()
        {
            return Ok(false);
        }
        type LatestProvRow = (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        );
        let latest: Option<LatestProvRow> = self
            .conn
            .query_row(
                "SELECT agent, repo_name, git_branch, session_id, prompt_summary, source, content_hash
                 FROM file_provenance
                 WHERE file_id = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                params![file_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()?;
        if let Some((a, r, b, s, p, src, ch)) = latest
            && a == input.agent
            && r == input.repo_name
            && b == input.git_branch
            && s == input.session_id
            && p == input.prompt_summary
            && src == input.source.as_db()
            && ch.as_deref() == content_hash
        {
            return Ok(false);
        }
        let now = unix_now_secs();
        self.conn.execute(
            "INSERT INTO file_provenance (
                file_id, agent, repo_name, git_branch, session_id, prompt_summary,
                source, content_hash, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                file_id,
                input.agent.as_deref(),
                input.repo_name.as_deref(),
                input.git_branch.as_deref(),
                input.session_id.as_deref(),
                input.prompt_summary.as_deref(),
                input.source.as_db(),
                content_hash,
                now,
            ],
        )?;
        Ok(true)
    }

    pub fn list_provenance(&self, file_id: i64) -> Result<Vec<ProvenanceRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, file_id, agent, repo_name, git_branch, session_id, prompt_summary,
                    source, content_hash, created_at
             FROM file_provenance
             WHERE file_id = ?1
             ORDER BY created_at DESC, id DESC
             LIMIT 20",
        )?;
        let rows = stmt
            .query_map(params![file_id], |row| {
                let source_raw: String = row.get(7)?;
                Ok(ProvenanceRecord {
                    id: row.get(0)?,
                    file_id: row.get(1)?,
                    agent: row.get(2)?,
                    repo_name: row.get(3)?,
                    git_branch: row.get(4)?,
                    session_id: row.get(5)?,
                    prompt_summary: row.get(6)?,
                    source: ProvenanceSource::from_db(&source_raw),
                    content_hash: row.get(8)?,
                    created_at: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_reality_cache(
        &self,
        file_id: i64,
        content_hash: &str,
        repo_stamp: &str,
    ) -> Result<Option<RealityReport>, CoreError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT summary_json FROM reality_cache
                 WHERE file_id = ?1 AND content_hash = ?2 AND repo_stamp = ?3",
                params![file_id, content_hash, repo_stamp],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|json| serde_json::from_str(&json).ok()))
    }

    pub fn save_reality_cache(
        &self,
        file_id: i64,
        report: &RealityReport,
    ) -> Result<(), CoreError> {
        let json = match serde_json::to_string(report) {
            Ok(s) if s.len() <= 256 * 1024 => s,
            _ => return Ok(()),
        };
        self.conn.execute(
            "INSERT INTO reality_cache (file_id, content_hash, repo_stamp, summary_json, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(file_id) DO UPDATE SET
               content_hash = excluded.content_hash,
               repo_stamp = excluded.repo_stamp,
               summary_json = excluded.summary_json,
               checked_at = excluded.checked_at",
            params![
                file_id,
                &report.content_hash,
                &report.repo_stamp,
                &json,
                report.checked_at,
            ],
        )?;
        Ok(())
    }
}

fn map_file_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileRow> {
    let read_hash: Option<String> = row.get(7)?;
    let current_hash: String = row.get(8)?;
    let status = match read_hash {
        None => FileStatus::Unread,
        Some(rh) if rh != current_hash => FileStatus::Changed,
        Some(_) => FileStatus::Read,
    };
    let triage_raw: String = row.get(15)?;
    let triage_override_raw: Option<String> = row.get(17)?;
    let review_raw: String = row.get(18)?;
    Ok(FileRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        project_name: row.get(2)?,
        rel_path: row.get(3)?,
        file_name: row.get(4)?,
        size: nonneg_u64(row.get::<_, i64>(5)?),
        modified_at: row.get(6)?,
        status,
        missing: row.get::<_, i64>(9)? != 0,
        diff_added: nonneg_usize(row.get::<_, i64>(10)?),
        diff_removed: nonneg_usize(row.get::<_, i64>(11)?),
        preview_text: row
            .get::<_, Option<String>>(12)
            .ok()
            .flatten()
            .map(|s| extract_first_preview(&s))
            .unwrap_or_default(),
        archived: row.get::<_, i64>(13)? != 0,
        pinned: row.get::<_, i64>(14)? != 0,
        triage_level: TriageLevel::from_db(&triage_raw),
        triage_reason: row.get(16)?,
        triage_override: triage_override_raw.as_deref().map(TriageLevel::from_db),
        review_state: ReviewState::from_db(&review_raw),
        stack_key: row.get(19)?,
        stack_rank: row.get(20)?,
        tags: Vec::new(),
        provenance: None,
    })
}

fn extract_first_preview(raw: &str) -> String {
    let mut in_frontmatter = false;
    let mut first_non_empty: Option<String> = None;
    for (idx, raw_line) in raw.lines().enumerate() {
        let trimmed = raw_line.trim();
        if idx == 0 && trimmed == "---" {
            in_frontmatter = true;
            continue;
        }
        if in_frontmatter {
            if trimmed == "---" || trimmed == "..." {
                in_frontmatter = false;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("```") {
            continue;
        }
        let is_heading = trimmed.starts_with('#');
        let cleaned = trimmed
            .trim_start_matches(['#', '>', '-', '*', '+'])
            .replace('`', "")
            .replace("**", "")
            .replace("__", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if cleaned.is_empty() {
            continue;
        }
        if is_heading {
            return truncate_preview(&cleaned, 120);
        }
        if first_non_empty.is_none() {
            first_non_empty = Some(cleaned);
        }
    }
    first_non_empty
        .map(|s| truncate_preview(&s, 120))
        .unwrap_or_default()
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn sort_file_rows(rows: &mut [FileRow], sort_by: &str) {
    if sort_by == "name" {
        rows.sort_by_cached_key(|row| {
            (
                !row.pinned,
                row.file_name.to_lowercase(),
                row.rel_path.to_lowercase(),
                row.id,
            )
        });
    }
}

fn status_from_hashes(read_hash: Option<&str>, current_hash: &str) -> FileStatus {
    match read_hash {
        None => FileStatus::Unread,
        Some(rh) if rh != current_hash => FileStatus::Changed,
        Some(_) => FileStatus::Read,
    }
}

/// Converts untrusted search input into safe quoted FTS5 prefix tokens so punctuation
/// or operators never trigger SQLite FTS5 syntax errors.
fn sanitize_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .take(12)
        .map(|tok| {
            let capped: String = tok.chars().take(64).collect();
            format!("\"{capped}\"*")
        })
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" AND "))
    }
}

fn nonneg_usize(v: i64) -> usize {
    usize::try_from(v.max(0)).unwrap_or(0)
}

fn nonneg_u64(v: i64) -> u64 {
    u64::try_from(v.max(0)).unwrap_or(0)
}

fn nonneg_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(0)
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn comments_persist_reanchor_and_mark_outdated() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("plan.md");
        std::fs::write(&file, "# Plan\n- keep me\n- drop table\n").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        crate::indexer::scan_project(&mut db, project.id).unwrap();
        let file_id = db.list_project_files(project.id).unwrap()[0].id;

        let c1 = db
            .add_comment(
                file_id,
                "- drop table",
                Some("Plan"),
                Some(3),
                Some(3),
                "Wait",
            )
            .unwrap();
        let c2 = db
            .add_comment(file_id, "- keep me", Some("Plan"), Some(2), Some(2), "Good")
            .unwrap();
        db.set_comment_status(c2.id, CommentStatus::Resolved)
            .unwrap();

        // Remove the quoted line: c1 becomes outdated, c2 stays resolved.
        db.reanchor_comments(file_id, "# Plan\n- keep me\n- archive table\n")
            .unwrap();
        let after_edit = db.list_comments(file_id).unwrap();
        let got_c1 = after_edit.iter().find(|c| c.id == c1.id).unwrap();
        let got_c2 = after_edit.iter().find(|c| c.id == c2.id).unwrap();
        assert_eq!(got_c1.status, CommentStatus::Outdated);
        assert_eq!(got_c2.status, CommentStatus::Resolved);

        // Re-introducing the quote on a new line re-anchors c1 as open.
        db.reanchor_comments(file_id, "# Plan\n\n## Steps\n- keep me\n- drop table\n")
            .unwrap();
        let restored = db.list_comments(file_id).unwrap();
        let got_c1_again = restored.iter().find(|c| c.id == c1.id).unwrap();
        assert_eq!(got_c1_again.status, CommentStatus::Open);
        assert_eq!(got_c1_again.line_start, Some(5));
        assert_eq!(got_c1_again.heading.as_deref(), Some("Steps"));

        db.delete_comment(c1.id).unwrap();
        assert_eq!(db.list_comments(file_id).unwrap().len(), 1);
    }

    #[test]
    fn fts5_search_finds_content_and_survives_hostile_queries() {
        let dir = TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("auth.md"),
            "# Auth refactor\nRotate refresh token on every wake.\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("notes.md"), "# Notes\nGrocery list.\n").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        crate::indexer::scan_project(&mut db, project.id).unwrap();
        db.backfill_search_for_project(project.id).unwrap();

        let hits = db.search_files("refresh token", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name, "auth.md");
        assert!(hits[0].snippet.to_lowercase().contains("refresh"));

        // Punctuation/operator injection must never error.
        for tricky in [
            "\"unclosed",
            "a OR b) AND (c",
            "auth-refactor*",
            "C++",
            "   ",
        ] {
            let _ = db.search_files(tricky, 20).unwrap();
        }
    }

    #[test]
    fn settings_extended_round_trip_defaults_and_sanitization() {
        let db = Database::open_in_memory().unwrap();
        let defaults = db.get_settings().unwrap();
        assert_eq!(defaults, AppSettings::default());
        assert!(!defaults.auto_hide_sidebar);
        assert_eq!(defaults.sidebar_style, "classic");
        assert_eq!(defaults.row_density, "comfortable");
        assert!(defaults.show_pane_navigator);
        assert!(defaults.same_text_size);
        assert_eq!(defaults.sort_by, "date");
        assert_eq!(defaults.doc_font, "serif");
        assert_eq!(defaults.line_width, 72);

        let updated = AppSettings {
            sidebar_width: 320,
            font_size: 20,
            editor_command: "cursor".to_string(),
            auto_hide_sidebar: true,
            sidebar_style: "combined".to_string(),
            row_density: "compact".to_string(),
            show_pane_navigator: false,
            same_text_size: false,
            sort_by: "name".to_string(),
            doc_font: "sans".to_string(),
            line_width: 84,
        };
        assert_eq!(db.update_settings(&updated).unwrap(), updated);
        assert_eq!(db.get_settings().unwrap(), updated);

        let invalid = AppSettings {
            sidebar_width: 999,
            font_size: 5,
            editor_command: "invalid-editor".to_string(),
            auto_hide_sidebar: true,
            sidebar_style: "floating".to_string(),
            row_density: "tiny".to_string(),
            show_pane_navigator: false,
            same_text_size: false,
            sort_by: "size".to_string(),
            doc_font: "mono".to_string(),
            line_width: 99,
        };
        let sanitized = db.update_settings(&invalid).unwrap();
        assert_eq!(sanitized.sidebar_width, MAX_SIDEBAR_WIDTH);
        assert_eq!(sanitized.font_size, MIN_FONT_SIZE);
        assert_eq!(sanitized.editor_command, "default");
        assert!(sanitized.auto_hide_sidebar);
        assert_eq!(sanitized.sidebar_style, "classic");
        assert_eq!(sanitized.row_density, "comfortable");
        assert!(!sanitized.show_pane_navigator);
        assert!(!sanitized.same_text_size);
        assert_eq!(sanitized.sort_by, "date");
        assert_eq!(sanitized.doc_font, "serif");
        assert_eq!(sanitized.line_width, 72);
        assert_eq!(db.get_settings().unwrap(), sanitized);
    }

    #[test]
    fn list_methods_respect_sort_by_setting() {
        let dir = TempDir::new().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let alpha = dir.path().join("Alpha.md");
        let beta = dir.path().join("beta.md");
        let zebra = dir.path().join("zebra.md");
        let sub_alpha = sub.join("alpha.md");
        std::fs::write(&beta, "# Beta\n").unwrap();
        std::fs::write(&alpha, "# Alpha\n").unwrap();
        std::fs::write(&sub_alpha, "# Sub Alpha\n").unwrap();
        std::fs::write(&zebra, "# Zebra\n").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        crate::indexer::scan_project(&mut db, project.id).unwrap();

        // Assign deterministic modified_at values: zebra newest, sub/alpha, Alpha, beta oldest.
        for (path, ts) in [
            (&beta, 100i64),
            (&alpha, 200i64),
            (&sub_alpha, 300i64),
            (&zebra, 400i64),
        ] {
            let canon = std::fs::canonicalize(path).unwrap();
            let fid = db
                .find_file_id_by_path(project.id, &canon)
                .unwrap()
                .unwrap();
            db.conn
                .execute(
                    "UPDATE files SET modified_at = ?1 WHERE id = ?2",
                    params![ts, fid],
                )
                .unwrap();
        }
        // Leave beta unread, mark others read to verify name sorting ignores status order in projects,
        // and mark all unread for inbox assertions later.
        let beta_id = db
            .find_file_id_by_path(project.id, &std::fs::canonicalize(&beta).unwrap())
            .unwrap()
            .unwrap();
        db.mark_unread(beta_id).unwrap();

        // Date sort (default): list_all_files newest-first.
        let all_date: Vec<String> = db
            .list_all_files()
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(
            all_date,
            vec!["zebra.md", "sub/alpha.md", "Alpha.md", "beta.md"]
        );

        // Name sort: case-insensitive file_name ASC, then rel_path ASC across all three list methods.
        db.update_settings(&AppSettings {
            sort_by: "name".to_string(),
            ..AppSettings::default()
        })
        .unwrap();

        let all_name: Vec<String> = db
            .list_all_files()
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(
            all_name,
            vec!["Alpha.md", "sub/alpha.md", "beta.md", "zebra.md"]
        );

        let proj_name: Vec<String> = db
            .list_project_files(project.id)
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(proj_name, all_name);

        for row in db.list_all_files().unwrap() {
            db.mark_unread(row.id).unwrap();
        }
        let inbox_name: Vec<String> = db
            .list_inbox()
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(inbox_name, all_name);

        // Switch back to date: inbox returns newest-first.
        db.update_settings(&AppSettings {
            sort_by: "date".to_string(),
            ..AppSettings::default()
        })
        .unwrap();
        let inbox_date: Vec<String> = db
            .list_inbox()
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(inbox_date, all_date);

        // Project list in date mode keeps unread-first (beta.md is unread, others too now).
        let proj_date: Vec<String> = db
            .list_project_files(project.id)
            .unwrap()
            .into_iter()
            .map(|r| r.rel_path)
            .collect();
        assert_eq!(proj_date, all_date);
    }
}
