use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::diff::diff_stats;

pub const MAX_VERSIONS_PER_FILE: usize = 200;
pub const MAX_TOTAL_HISTORY_BYTES: u64 = 500 * 1024 * 1024;
pub const MAX_SINGLE_VERSION_BYTES: usize = 2 * 1024 * 1024;

const ENABLED_META_KEY: &str = "enabled";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VersionSource {
    App,
    Outside,
}

impl VersionSource {
    fn as_db(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Outside => "outside",
        }
    }

    fn from_db(value: &str) -> Result<Self, CoreError> {
        match value {
            "app" => Ok(Self::App),
            "outside" => Ok(Self::Outside),
            other => Err(CoreError::History(format!(
                "invalid version source in history database: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub id: i64,
    pub file_path: String,
    pub version_number: usize,
    pub hash: String,
    pub byte_len: u64,
    pub source: VersionSource,
    pub created_at: i64,
    pub pinned_reviewed: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStatus {
    pub enabled: bool,
    pub healthy: bool,
    pub error_message: Option<String>,
    pub total_versions: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordResult {
    pub version_id: Option<i64>,
    pub deduplicated: bool,
    pub pruned_count: usize,
}

pub struct HistoryStore {
    conn: Connection,
}

impl HistoryStore {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .map_err(|e| CoreError::History(format!("failed to open history database: {e}")))?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")
            .map_err(|e| CoreError::History(format!("failed to configure history timeout: {e}")))?;
        check_conn_healthy(&conn)?;
        let store = Self { conn };
        store.configure_and_init()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.configure_and_init()?;
        Ok(store)
    }

    fn configure_and_init(&self) -> Result<(), CoreError> {
        self.conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;

             CREATE TABLE IF NOT EXISTS blobs (
                 hash TEXT PRIMARY KEY,
                 raw_len INTEGER NOT NULL,
                 compressed_len INTEGER NOT NULL,
                 data BLOB NOT NULL
             );

             CREATE TABLE IF NOT EXISTS versions (
                 id INTEGER PRIMARY KEY,
                 file_path TEXT NOT NULL,
                 hash TEXT NOT NULL REFERENCES blobs(hash),
                 source TEXT NOT NULL CHECK (source IN ('app', 'outside')),
                 created_at INTEGER NOT NULL,
                 pinned_reviewed INTEGER NOT NULL DEFAULT 0,
                 added_lines INTEGER NOT NULL DEFAULT 0,
                 removed_lines INTEGER NOT NULL DEFAULT 0
             );

             CREATE INDEX IF NOT EXISTS idx_versions_file_id ON versions(file_path, id DESC);
             CREATE INDEX IF NOT EXISTS idx_versions_hash ON versions(hash);

             CREATE TABLE IF NOT EXISTS history_meta (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );",
        )?;
        Ok(())
    }

    pub fn is_enabled(&self) -> Result<bool, CoreError> {
        is_enabled_conn(&self.conn)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), CoreError> {
        let value = if enabled { "true" } else { "false" };
        self.conn.execute(
            "INSERT INTO history_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![ENABLED_META_KEY, value],
        )?;
        Ok(())
    }

    pub fn status(&self) -> Result<HistoryStatus, CoreError> {
        if let Err(err) = self.check_healthy() {
            return Ok(HistoryStatus {
                enabled: false,
                healthy: false,
                error_message: Some(err.to_string()),
                total_versions: 0,
                total_bytes: 0,
            });
        }
        let enabled = self.is_enabled()?;
        let total_versions = nonneg_usize(self.conn.query_row(
            "SELECT COUNT(*) FROM versions",
            [],
            |row| row.get::<_, i64>(0),
        )?);
        let total_bytes = total_blob_bytes(&self.conn)?;
        Ok(HistoryStatus {
            enabled,
            healthy: true,
            error_message: None,
            total_versions,
            total_bytes,
        })
    }

    pub fn check_healthy(&self) -> Result<(), CoreError> {
        check_conn_healthy(&self.conn)
    }

    pub fn record_version(
        &mut self,
        file_path: &Path,
        bytes: &[u8],
        source: VersionSource,
        pinned_reviewed: bool,
    ) -> Result<RecordResult, CoreError> {
        if bytes.len() > MAX_SINGLE_VERSION_BYTES || !self.is_enabled()? {
            return Ok(noop_record_result());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !is_enabled_conn(&tx)? {
            return Ok(noop_record_result());
        }
        let path_key = path_key(file_path);
        let result = record_version_tx(&tx, &path_key, bytes, source, pinned_reviewed)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn has_versions_for_file(&self, file_path: &Path) -> Result<bool, CoreError> {
        let key = path_key(file_path);
        has_versions_for_file_conn(&self.conn, &key)
    }

    pub fn record_baseline_if_missing(
        &mut self,
        file_path: &Path,
        bytes: &[u8],
        pinned_reviewed: bool,
    ) -> Result<RecordResult, CoreError> {
        if bytes.len() > MAX_SINGLE_VERSION_BYTES || !self.is_enabled()? {
            return Ok(noop_record_result());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let key = path_key(file_path);
        if !is_enabled_conn(&tx)? || has_versions_for_file_conn(&tx, &key)? {
            return Ok(noop_record_result());
        }
        let result = record_version_tx(&tx, &key, bytes, VersionSource::Outside, pinned_reviewed)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn pin_reviewed_hash(&self, file_path: &Path, hash: &str) -> Result<(), CoreError> {
        let key = path_key(file_path);
        let tx = self.conn.unchecked_transaction()?;
        let target_id: Option<i64> = tx
            .query_row(
                "SELECT id
                 FROM versions
                 WHERE file_path = ?1 AND hash = ?2
                 ORDER BY id DESC
                 LIMIT 1",
                params![key.as_ref(), hash],
                |row| row.get(0),
            )
            .optional()?;
        let Some(target_id) = target_id else {
            tx.commit()?;
            return Ok(());
        };
        tx.execute(
            "UPDATE versions
             SET pinned_reviewed = 0
             WHERE file_path = ?1 AND pinned_reviewed = 1 AND id != ?2",
            params![key.as_ref(), target_id],
        )?;
        tx.execute(
            "UPDATE versions
             SET pinned_reviewed = 1
             WHERE id = ?1",
            params![target_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_versions(&self, file_path: &Path) -> Result<Vec<VersionMeta>, CoreError> {
        let key = path_key(file_path);
        let mut stmt = self.conn.prepare(
            "SELECT v.id, v.file_path, v.hash, b.raw_len, v.source, v.created_at,
                    v.pinned_reviewed, v.added_lines, v.removed_lines
             FROM versions v
             JOIN blobs b ON b.hash = v.hash
             WHERE v.file_path = ?1
             ORDER BY v.id ASC",
        )?;
        let rows = stmt.query_map(params![key.as_ref()], |row| {
            let id: i64 = row.get(0)?;
            let file_path: String = row.get(1)?;
            let hash: String = row.get(2)?;
            let raw_len: i64 = row.get(3)?;
            let source_raw: String = row.get(4)?;
            let created_at: i64 = row.get(5)?;
            let pinned_raw: i64 = row.get(6)?;
            let added_raw: i64 = row.get(7)?;
            let removed_raw: i64 = row.get(8)?;
            Ok((
                id,
                file_path,
                hash,
                raw_len,
                source_raw,
                created_at,
                pinned_raw,
                added_raw,
                removed_raw,
            ))
        })?;

        let mut versions = Vec::new();
        for row in rows {
            let (
                id,
                file_path,
                hash,
                raw_len,
                source_raw,
                created_at,
                pinned_raw,
                added_raw,
                removed_raw,
            ) = row?;
            versions.push(VersionMeta {
                id,
                file_path,
                version_number: versions.len() + 1,
                hash,
                byte_len: nonneg_u64(raw_len),
                source: VersionSource::from_db(&source_raw)?,
                created_at,
                pinned_reviewed: pinned_raw != 0,
                added_lines: nonneg_usize(added_raw),
                removed_lines: nonneg_usize(removed_raw),
                is_current: false,
            });
        }
        if let Some(last) = versions.last_mut() {
            last.is_current = true;
        }
        Ok(versions)
    }

    pub fn get_version_bytes(
        &self,
        file_path: &Path,
        version_id: i64,
    ) -> Result<Option<Vec<u8>>, CoreError> {
        let key = path_key(file_path);
        let blob: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT b.data
                 FROM versions v
                 JOIN blobs b ON b.hash = v.hash
                 WHERE v.id = ?1 AND v.file_path = ?2",
                params![version_id, key.as_ref()],
                |row| row.get(0),
            )
            .optional()?;
        match blob {
            Some(compressed) => Ok(Some(decompress_bounded(&compressed)?)),
            None => Ok(None),
        }
    }

    pub fn delete_file_history(&mut self, file_path: &Path) -> Result<usize, CoreError> {
        let key = path_key(file_path);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let deleted = tx.execute(
            "DELETE FROM versions WHERE file_path = ?1",
            params![key.as_ref()],
        )?;
        delete_orphaned_blobs(&tx)?;
        tx.commit()?;
        self.purge_after_delete(false)?;
        Ok(deleted)
    }

    pub fn delete_all_history(&mut self) -> Result<usize, CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let deleted = tx.execute("DELETE FROM versions", [])?;
        tx.execute("DELETE FROM blobs", [])?;
        tx.commit()?;
        self.purge_after_delete(true)?;
        Ok(deleted)
    }

    fn purge_after_delete(&self, vacuum: bool) -> Result<(), CoreError> {
        let _ = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        if vacuum {
            self.conn.execute_batch("VACUUM;")?;
            let _ = self
                .conn
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(())
    }

    pub fn has_any_version_with_hash(
        &self,
        hash: &str,
        excluding_path: &Path,
    ) -> Result<bool, CoreError> {
        let key = path_key(excluding_path);
        let found: Option<()> = self
            .conn
            .query_row(
                "SELECT 1 FROM versions WHERE hash = ?1 AND file_path != ?2 LIMIT 1",
                params![hash, key.as_ref()],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }
}

fn check_conn_healthy(conn: &Connection) -> Result<(), CoreError> {
    let result: String = conn
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(|e| CoreError::History(format!("history integrity check failed: {e}")))?;
    if result != "ok" {
        return Err(CoreError::History(format!(
            "history integrity check failed: {result}"
        )));
    }
    Ok(())
}

fn is_enabled_conn(conn: &Connection) -> Result<bool, CoreError> {
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM history_meta WHERE key = ?1",
            params![ENABLED_META_KEY],
            |row| row.get(0),
        )
        .optional()?;
    match value.as_deref() {
        None | Some("true") | Some("1") => Ok(true),
        Some("false") | Some("0") => Ok(false),
        Some(other) => Err(CoreError::History(format!(
            "invalid history enabled flag: {other}"
        ))),
    }
}

fn has_versions_for_file_conn(conn: &Connection, file_path: &str) -> Result<bool, CoreError> {
    let found: Option<()> = conn
        .query_row(
            "SELECT 1 FROM versions WHERE file_path = ?1 LIMIT 1",
            params![file_path],
            |_| Ok(()),
        )
        .optional()?;
    Ok(found.is_some())
}

fn total_blob_bytes(conn: &Connection) -> Result<u64, CoreError> {
    let sum: i64 = conn.query_row(
        "SELECT COALESCE(SUM(compressed_len), 0) FROM blobs",
        [],
        |row| row.get(0),
    )?;
    Ok(nonneg_u64(sum))
}

fn record_version_tx(
    tx: &Transaction<'_>,
    file_path: &str,
    bytes: &[u8],
    source: VersionSource,
    pinned_reviewed: bool,
) -> Result<RecordResult, CoreError> {
    let hash = blake3::hash(bytes).to_hex().to_string();

    let latest: Option<(i64, String, i64)> = tx
        .query_row(
            "SELECT id, hash, pinned_reviewed
             FROM versions
             WHERE file_path = ?1
             ORDER BY id DESC
             LIMIT 1",
            params![file_path],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;

    if let Some((latest_id, latest_hash, latest_pinned)) = &latest
        && *latest_hash == hash
    {
        if pinned_reviewed {
            tx.execute(
                "UPDATE versions
                 SET pinned_reviewed = 0
                 WHERE file_path = ?1 AND pinned_reviewed = 1 AND id != ?2",
                params![file_path, latest_id],
            )?;
            if *latest_pinned == 0 {
                tx.execute(
                    "UPDATE versions SET pinned_reviewed = 1 WHERE id = ?1",
                    params![latest_id],
                )?;
            }
        }
        return Ok(RecordResult {
            version_id: Some(*latest_id),
            deduplicated: true,
            pruned_count: 0,
        });
    }

    let (added_lines, removed_lines) = match &latest {
        Some((_, prev_hash, _)) => {
            let prev_compressed: Vec<u8> = tx.query_row(
                "SELECT data FROM blobs WHERE hash = ?1",
                params![prev_hash],
                |row| row.get(0),
            )?;
            let prev_bytes = decompress_bounded(&prev_compressed)?;
            diff_stats(&prev_bytes, bytes)
        }
        None => (0, 0),
    };

    let blob_exists: bool = tx
        .query_row(
            "SELECT 1 FROM blobs WHERE hash = ?1 LIMIT 1",
            params![&hash],
            |_| Ok(()),
        )
        .optional()?
        .is_some();

    if !blob_exists {
        let compressed = compress_bytes(bytes)?;
        let raw_len = usize_to_i64(bytes.len());
        let compressed_len = usize_to_i64(compressed.len());
        tx.execute(
            "INSERT INTO blobs (hash, raw_len, compressed_len, data)
             VALUES (?1, ?2, ?3, ?4)",
            params![&hash, raw_len, compressed_len, compressed],
        )?;
    }

    if pinned_reviewed {
        tx.execute(
            "UPDATE versions
             SET pinned_reviewed = 0
             WHERE file_path = ?1 AND pinned_reviewed = 1",
            params![file_path],
        )?;
    }

    let created_at = unix_now_secs();
    let pinned_int: i64 = if pinned_reviewed { 1 } else { 0 };
    tx.execute(
        "INSERT INTO versions (
             file_path, hash, source, created_at, pinned_reviewed, added_lines, removed_lines
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            file_path,
            &hash,
            source.as_db(),
            created_at,
            pinned_int,
            usize_to_i64(added_lines),
            usize_to_i64(removed_lines),
        ],
    )?;
    let version_id = tx.last_insert_rowid();

    let pruned_count = enforce_limits_inner(
        tx,
        Some(version_id),
        MAX_VERSIONS_PER_FILE,
        MAX_TOTAL_HISTORY_BYTES,
    )?;

    Ok(RecordResult {
        version_id: Some(version_id),
        deduplicated: false,
        pruned_count,
    })
}

#[cfg(test)]
fn enforce_limits_with(
    tx: &Transaction<'_>,
    max_per_file: usize,
    max_total_bytes: u64,
) -> Result<usize, CoreError> {
    enforce_limits_inner(tx, None, max_per_file, max_total_bytes)
}

fn enforce_limits_inner(
    tx: &Transaction<'_>,
    protect_version_id: Option<i64>,
    max_per_file: usize,
    max_total_bytes: u64,
) -> Result<usize, CoreError> {
    let mut pruned = 0usize;

    // 1. Per-file cap: drop oldest non-pinned rows while never dropping the newest row.
    let over_cap_files: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT file_path
             FROM versions
             GROUP BY file_path
             HAVING COUNT(*) > ?1",
        )?;
        let rows = stmt.query_map(params![usize_to_i64(max_per_file)], |row| {
            row.get::<_, String>(0)
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    for file_path in over_cap_files {
        let (total_count, newest_id): (usize, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(MAX(id), 0)
             FROM versions
             WHERE file_path = ?1",
            params![&file_path],
            |row| Ok((nonneg_usize(row.get::<_, i64>(0)?), row.get::<_, i64>(1)?)),
        )?;
        let excess = total_count.saturating_sub(max_per_file);
        if excess == 0 {
            continue;
        }
        let ids_to_drop: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id
                 FROM versions
                 WHERE file_path = ?1
                   AND pinned_reviewed = 0
                   AND id != ?2
                   AND (?3 IS NULL OR id != ?3)
                 ORDER BY id ASC
                 LIMIT ?4",
            )?;
            let rows = stmt.query_map(
                params![
                    &file_path,
                    newest_id,
                    protect_version_id,
                    usize_to_i64(excess),
                ],
                |row| row.get::<_, i64>(0),
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for id in ids_to_drop {
            pruned += tx.execute("DELETE FROM versions WHERE id = ?1", params![id])?;
        }
    }

    // Reclaim orphaned blobs after per-file pruning so global usage reflects live versions.
    delete_orphaned_blobs(tx)?;

    // 2. Global cap: drop oldest non-pinned, non-latest rows across all files while over
    // max_total_bytes so every file keeps its sole current version.
    let mut total_bytes = total_blob_bytes(tx)?;
    while total_bytes > max_total_bytes {
        let candidate: Option<(i64, String)> = tx
            .query_row(
                "SELECT v.id, v.hash
                 FROM versions v
                 WHERE v.pinned_reviewed = 0
                   AND (?1 IS NULL OR v.id != ?1)
                   AND EXISTS (
                       SELECT 1
                       FROM versions newer
                       WHERE newer.file_path = v.file_path
                         AND newer.id > v.id
                   )
                 ORDER BY v.id ASC
                 LIMIT 1",
                params![protect_version_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let Some((id, hash)) = candidate else {
            break;
        };
        pruned += tx.execute("DELETE FROM versions WHERE id = ?1", params![id])?;

        let still_referenced: bool = tx
            .query_row(
                "SELECT 1 FROM versions WHERE hash = ?1 LIMIT 1",
                params![&hash],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !still_referenced {
            let freed: Option<i64> = tx
                .query_row(
                    "DELETE FROM blobs WHERE hash = ?1 RETURNING compressed_len",
                    params![&hash],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(len) = freed {
                total_bytes = total_bytes.saturating_sub(nonneg_u64(len));
            }
        }
    }

    // 3. Final orphan sweep.
    delete_orphaned_blobs(tx)?;

    Ok(pruned)
}

fn delete_orphaned_blobs(tx: &Transaction<'_>) -> Result<usize, CoreError> {
    let deleted = tx.execute(
        "DELETE FROM blobs
         WHERE NOT EXISTS (
             SELECT 1 FROM versions v WHERE v.hash = blobs.hash
         )",
        [],
    )?;
    Ok(deleted)
}

fn compress_bytes(bytes: &[u8]) -> Result<Vec<u8>, CoreError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .map_err(|e| CoreError::History(format!("failed to compress version: {e}")))?;
    encoder
        .finish()
        .map_err(|e| CoreError::History(format!("failed to finalize compressed version: {e}")))
}

fn decompress_bounded(compressed: &[u8]) -> Result<Vec<u8>, CoreError> {
    let limit = (MAX_SINGLE_VERSION_BYTES as u64) + 1;
    let decoder = ZlibDecoder::new(compressed);
    let mut limited = decoder.take(limit);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|e| CoreError::History(format!("failed to decompress version: {e}")))?;
    if out.len() > MAX_SINGLE_VERSION_BYTES {
        return Err(CoreError::History(format!(
            "decompressed version exceeds {MAX_SINGLE_VERSION_BYTES} byte limit"
        )));
    }
    Ok(out)
}

fn noop_record_result() -> RecordResult {
    RecordResult {
        version_id: None,
        deduplicated: false,
        pruned_count: 0,
    }
}

fn path_key(path: &Path) -> Cow<'_, str> {
    path.to_string_lossy()
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn nonneg_usize(v: i64) -> usize {
    usize::try_from(v.max(0)).unwrap_or(0)
}

fn nonneg_u64(v: i64) -> u64 {
    u64::try_from(v.max(0)).unwrap_or(0)
}

fn usize_to_i64(v: usize) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn blob_count(store: &HistoryStore) -> i64 {
        store
            .conn
            .query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))
            .unwrap()
    }

    fn version_count(store: &HistoryStore) -> i64 {
        store
            .conn
            .query_row("SELECT COUNT(*) FROM versions", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn dedup_consecutive_and_cross_file_compressed_blob_reuse() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file_a = Path::new("project/a.md");
        let file_b = Path::new("project/b.md");
        let content = "# Heading\nThis is a repetitive markdown line for compression testing.\n"
            .repeat(60)
            .into_bytes();

        let first = store
            .record_version(file_a, &content, VersionSource::Outside, false)
            .unwrap();
        assert!(!first.deduplicated);
        assert!(first.version_id.is_some());
        assert_eq!(blob_count(&store), 1);

        // Consecutive identical content on the same file deduplicates and can promote pin.
        let dup = store
            .record_version(file_a, &content, VersionSource::App, true)
            .unwrap();
        assert!(dup.deduplicated);
        assert_eq!(dup.version_id, first.version_id);
        assert_eq!(version_count(&store), 1);
        assert_eq!(blob_count(&store), 1);

        let versions_a = store.list_versions(file_a).unwrap();
        assert_eq!(versions_a.len(), 1);
        assert_eq!(versions_a[0].version_number, 1);
        assert!(versions_a[0].pinned_reviewed);
        assert!(versions_a[0].is_current);
        assert_eq!(versions_a[0].byte_len, content.len() as u64);

        // Only file_a has this hash so far.
        let hash = blake3::hash(&content).to_hex().to_string();
        assert!(!store.has_any_version_with_hash(&hash, file_a).unwrap());

        // Recording identical content for a second file creates a version row but reuses the blob.
        let second = store
            .record_version(file_b, &content, VersionSource::Outside, false)
            .unwrap();
        assert!(!second.deduplicated);
        assert_eq!(version_count(&store), 2);
        assert_eq!(blob_count(&store), 1);

        let status = store.status().unwrap();
        assert!(status.healthy);
        assert!(status.enabled);
        assert_eq!(status.total_versions, 2);
        assert!(status.total_bytes > 0);
        assert!(status.total_bytes < content.len() as u64);

        // Cross-file hash check sees the other file.
        assert!(store.has_any_version_with_hash(&hash, file_a).unwrap());

        // Single-version over limit is ignored.
        let oversized = vec![b'x'; MAX_SINGLE_VERSION_BYTES + 1];
        let ignored = store
            .record_version(file_a, &oversized, VersionSource::Outside, false)
            .unwrap();
        assert_eq!(ignored, noop_record_result());

        // Round-trip bytes match.
        let loaded = store
            .get_version_bytes(file_a, first.version_id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(loaded, content);
    }

    #[test]
    fn disabling_stops_recording_and_preserves_existing_versions() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file = Path::new("project/notes.md");

        let v1 = store
            .record_version(file, b"v1\n", VersionSource::Outside, false)
            .unwrap();
        assert!(v1.version_id.is_some());

        store.set_enabled(false).unwrap();
        assert!(!store.is_enabled().unwrap());

        let skipped = store
            .record_version(file, b"v2\n", VersionSource::App, false)
            .unwrap();
        assert_eq!(skipped, noop_record_result());
        let baseline_skipped = store
            .record_baseline_if_missing(Path::new("project/new.md"), b"new\n", false)
            .unwrap();
        assert_eq!(baseline_skipped, noop_record_result());

        let versions = store.list_versions(file).unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].id, v1.version_id.unwrap());
        assert!(!store.status().unwrap().enabled);
    }

    #[test]
    fn reenabling_and_record_baseline_if_missing_only_adds_missing_files() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let existing = Path::new("project/existing.md");
        let fresh = Path::new("project/fresh.md");

        store
            .record_version(existing, b"original\n", VersionSource::App, false)
            .unwrap();
        store.set_enabled(false).unwrap();
        store.set_enabled(true).unwrap();

        let existing_res = store
            .record_baseline_if_missing(existing, b"changed while off\n", true)
            .unwrap();
        assert_eq!(existing_res, noop_record_result());
        assert_eq!(store.list_versions(existing).unwrap().len(), 1);

        let fresh_res = store
            .record_baseline_if_missing(fresh, b"baseline\n", true)
            .unwrap();
        assert!(fresh_res.version_id.is_some());
        assert!(!fresh_res.deduplicated);

        let fresh_versions = store.list_versions(fresh).unwrap();
        assert_eq!(fresh_versions.len(), 1);
        assert_eq!(fresh_versions[0].source, VersionSource::Outside);
        assert!(fresh_versions[0].pinned_reviewed);

        // Second baseline call for the now-tracked file is a no-op.
        let second_res = store
            .record_baseline_if_missing(fresh, b"later\n", false)
            .unwrap();
        assert_eq!(second_res, noop_record_result());
        assert_eq!(store.list_versions(fresh).unwrap().len(), 1);
    }

    #[test]
    fn per_file_cap_drops_oldest_and_preserves_pinned_and_newest() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file = Path::new("project/changelog.md");

        // Record 205 versions with version #1 pinned as reviewed.
        let mut pinned_id = 0;
        let mut last_id = 0;
        for i in 0..205usize {
            let content = format!("entry {i}\n").into_bytes();
            let res = store
                .record_version(file, &content, VersionSource::Outside, i == 0)
                .unwrap();
            let id = res.version_id.unwrap();
            if i == 0 {
                pinned_id = id;
            }
            last_id = id;
        }

        let versions = store.list_versions(file).unwrap();
        assert_eq!(versions.len(), MAX_VERSIONS_PER_FILE);
        assert!(
            versions
                .iter()
                .any(|v| v.id == pinned_id && v.pinned_reviewed)
        );
        assert_eq!(versions.last().unwrap().id, last_id);
        assert!(versions.last().unwrap().is_current);
        assert_eq!(
            versions.last().unwrap().version_number,
            MAX_VERSIONS_PER_FILE
        );
        // Versions #2..=#6 (ids pinned_id+1 ..= pinned_id+5) must have been pruned.
        for dropped in (pinned_id + 1)..=(pinned_id + 5) {
            assert!(!versions.iter().any(|v| v.id == dropped));
        }
        assert_eq!(blob_count(&store), MAX_VERSIONS_PER_FILE as i64);

        // Also test enforce_limits_with directly with a tight cap and multi-pinned legacy rows.
        let small = Path::new("project/small.md");
        let s1 = store
            .record_version(small, b"s1\n", VersionSource::Outside, true)
            .unwrap()
            .version_id
            .unwrap();
        let s2 = store
            .record_version(small, b"s2\n", VersionSource::Outside, true)
            .unwrap()
            .version_id
            .unwrap();
        let s3 = store
            .record_version(small, b"s3\n", VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        // Force both s1 and s2 pinned to verify enforce_limits_with never drops any pinned row.
        store
            .conn
            .execute(
                "UPDATE versions SET pinned_reviewed = 1 WHERE id = ?1",
                params![s1],
            )
            .unwrap();

        let tx = store.conn.transaction().unwrap();
        let pruned = enforce_limits_with(&tx, 1, u64::MAX).unwrap();
        tx.commit().unwrap();
        // Only unpinned rows beyond newest can be dropped; s1, s2 (pinned) and s3 (newest) stay.
        assert_eq!(pruned, MAX_VERSIONS_PER_FILE - 2);
        let small_versions = store.list_versions(small).unwrap();
        let small_ids: Vec<i64> = small_versions.iter().map(|v| v.id).collect();
        assert_eq!(small_ids, vec![s1, s2, s3]);
    }

    #[test]
    fn repeated_pinned_saves_keep_only_single_pin_and_prune_past_cap() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file = Path::new("project/reviewed.md");

        let mut last_id = 0;
        for i in 0..205usize {
            let content = format!("reviewed draft {i}\n").into_bytes();
            let res = store
                .record_version(file, &content, VersionSource::App, true)
                .unwrap();
            last_id = res.version_id.unwrap();
        }

        let versions = store.list_versions(file).unwrap();
        assert_eq!(versions.len(), MAX_VERSIONS_PER_FILE);
        let pinned: Vec<_> = versions.iter().filter(|v| v.pinned_reviewed).collect();
        assert_eq!(pinned.len(), 1);
        assert_eq!(pinned[0].id, last_id);
        assert_eq!(blob_count(&store), MAX_VERSIONS_PER_FILE as i64);

        // Consecutive duplicate with pinned_reviewed=true keeps only that single pinned row.
        let latest_bytes = format!("reviewed draft {}\n", 204).into_bytes();
        let dup = store
            .record_version(file, &latest_bytes, VersionSource::App, true)
            .unwrap();
        assert!(dup.deduplicated);
        let pinned_after: Vec<_> = store
            .list_versions(file)
            .unwrap()
            .into_iter()
            .filter(|v| v.pinned_reviewed)
            .collect();
        assert_eq!(pinned_after.len(), 1);
        assert_eq!(pinned_after[0].id, last_id);
    }

    #[test]
    fn global_cap_drops_oldest_non_pinned_and_gcs_orphaned_blobs() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file_a = Path::new("project/a.md");
        let file_b = Path::new("project/b.md");
        let file_c = Path::new("project/c.md");

        let mk_payload = |seed: u8| -> Vec<u8> {
            // Pseudo-random deterministic bytes so zlib keeps blobs sizable.
            let mut state = u32::from(seed) + 1;
            (0..2048)
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 24) as u8
                })
                .collect()
        };

        let shared = mk_payload(1);
        let unique_b = mk_payload(2);
        let unique_c = mk_payload(3);

        // v1 (pinned) on A, v2 (unpinned, shared blob) on A, v3 (unpinned, quiet sole latest) on B,
        // v4 (unpinned, shared blob) on C, v5 (unpinned, latest tiny) on A, v6 (unpinned, latest) on C.
        let v1_pinned = store
            .record_version(file_a, &mk_payload(9), VersionSource::Outside, true)
            .unwrap()
            .version_id
            .unwrap();
        let v2_shared_a = store
            .record_version(file_a, &shared, VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        let v3_b_quiet_latest = store
            .record_version(file_b, &unique_b, VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        let v4_shared_c = store
            .record_version(file_c, &shared, VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        let v5_a_latest = store
            .record_version(file_a, b"latest a\n", VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        let v6_c_latest = store
            .record_version(file_c, &unique_c, VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();

        let status_before = store.status().unwrap();
        assert_eq!(status_before.total_versions, 6);
        assert_eq!(blob_count(&store), 5);

        // Tight cap forces global pruning: v2_shared_a and v4_shared_c drop and free the shared
        // blob, while v1_pinned and each file's latest row (v3_b_quiet_latest, v5_a_latest,
        // v6_c_latest) are preserved.
        let cap = status_before.total_bytes / 10;
        let tx = store.conn.transaction().unwrap();
        let pruned = enforce_limits_with(&tx, MAX_VERSIONS_PER_FILE, cap).unwrap();
        tx.commit().unwrap();

        assert_eq!(pruned, 2);
        let remaining_ids: Vec<i64> = {
            let mut stmt = store
                .conn
                .prepare("SELECT id FROM versions ORDER BY id ASC")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert_eq!(
            remaining_ids,
            vec![v1_pinned, v3_b_quiet_latest, v5_a_latest, v6_c_latest]
        );
        assert!(!remaining_ids.contains(&v2_shared_a));
        assert!(!remaining_ids.contains(&v4_shared_c));
        assert_eq!(blob_count(&store), 4);
    }

    #[test]
    fn get_version_bytes_blocks_cross_file_ids_and_decompression_bombs() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file_a = Path::new("project/a.md");
        let file_b = Path::new("project/b.md");

        let id_a = store
            .record_version(file_a, b"secret a\n", VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        assert!(store.get_version_bytes(file_b, id_a).unwrap().is_none());

        // Craft a tiny zlib payload that expands beyond MAX_SINGLE_VERSION_BYTES.
        let bomb_raw = vec![0u8; MAX_SINGLE_VERSION_BYTES + 1024];
        let bomb_compressed = compress_bytes(&bomb_raw).unwrap();
        assert!(bomb_compressed.len() < 16 * 1024);

        let bomb_hash = blake3::hash(&bomb_raw).to_hex().to_string();
        store
            .conn
            .execute(
                "INSERT INTO blobs (hash, raw_len, compressed_len, data)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    &bomb_hash,
                    10i64,
                    usize_to_i64(bomb_compressed.len()),
                    bomb_compressed,
                ],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO versions (file_path, hash, source, created_at, pinned_reviewed, added_lines, removed_lines)
                 VALUES (?1, ?2, 'outside', 0, 0, 0, 0)",
                params![path_key(file_a).as_ref(), &bomb_hash],
            )
            .unwrap();
        let bomb_id = store.conn.last_insert_rowid();

        let err = store.get_version_bytes(file_a, bomb_id).unwrap_err();
        assert!(matches!(err, CoreError::History(_)));
    }

    #[test]
    fn delete_file_and_delete_all_remove_orphaned_blobs_and_preserve_enabled() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("history.db");
        let mut store = HistoryStore::open(&db_path).unwrap();
        let secure_delete: i64 = store
            .conn
            .query_row("PRAGMA secure_delete", [], |r| r.get(0))
            .unwrap();
        assert_eq!(secure_delete, 1);

        let file_a = Path::new("project/a.md");
        let file_b = Path::new("project/b.md");

        store
            .record_version(file_a, b"shared\n", VersionSource::Outside, false)
            .unwrap();
        store
            .record_version(file_a, b"only a\n", VersionSource::App, false)
            .unwrap();
        store
            .record_version(file_b, b"shared\n", VersionSource::Outside, false)
            .unwrap();
        assert_eq!(version_count(&store), 3);
        assert_eq!(blob_count(&store), 2);

        let deleted_a = store.delete_file_history(file_a).unwrap();
        assert_eq!(deleted_a, 2);
        assert_eq!(version_count(&store), 1);
        assert_eq!(blob_count(&store), 1); // "shared\n" kept for file_b
        assert!(store.check_healthy().is_ok());

        store.set_enabled(false).unwrap();
        let deleted_all = store.delete_all_history().unwrap();
        assert_eq!(deleted_all, 1);
        assert_eq!(version_count(&store), 0);
        assert_eq!(blob_count(&store), 0);
        assert!(!store.is_enabled().unwrap());
        assert!(store.check_healthy().is_ok());
    }

    #[test]
    fn damaged_or_non_sqlite_history_db_returns_error() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("nested").join("history.db");
        std::fs::create_dir_all(db_path.parent().unwrap()).unwrap();
        std::fs::write(&db_path, b"not a sqlite database at all").unwrap();

        let err = match HistoryStore::open(&db_path) {
            Ok(_) => panic!("expected error for non-SQLite file"),
            Err(err) => err,
        };
        assert!(matches!(err, CoreError::History(_)));

        // Valid path inside a not-yet-created directory opens cleanly.
        let fresh_path = dir.path().join("fresh").join("history.db");
        let mut store = HistoryStore::open(&fresh_path).unwrap();
        store
            .record_version(Path::new("a.md"), b"ok\n", VersionSource::Outside, false)
            .unwrap();
        assert!(store.check_healthy().is_ok());
        assert_eq!(store.status().unwrap().total_versions, 1);
    }

    #[test]
    fn pin_reviewed_hash_unpins_previous_and_pins_newest_match() {
        let mut store = HistoryStore::open_in_memory().unwrap();
        let file = Path::new("project/spec.md");

        let v1_bytes = b"version one\n";
        let v2_bytes = b"version two\n";
        let v1_hash = blake3::hash(v1_bytes).to_hex().to_string();
        let v2_hash = blake3::hash(v2_bytes).to_hex().to_string();

        let v1 = store
            .record_version(file, v1_bytes, VersionSource::Outside, true)
            .unwrap()
            .version_id
            .unwrap();
        let v2 = store
            .record_version(file, v2_bytes, VersionSource::Outside, false)
            .unwrap()
            .version_id
            .unwrap();
        let v3 = store
            .record_version(file, v1_bytes, VersionSource::App, false)
            .unwrap()
            .version_id
            .unwrap();

        // Pinning v1_hash should unpin v1 and pin v3 (the newest row with v1_hash).
        store.pin_reviewed_hash(file, &v1_hash).unwrap();
        let list = store.list_versions(file).unwrap();
        assert!(!list.iter().find(|v| v.id == v1).unwrap().pinned_reviewed);
        assert!(!list.iter().find(|v| v.id == v2).unwrap().pinned_reviewed);
        assert!(list.iter().find(|v| v.id == v3).unwrap().pinned_reviewed);

        // Pinning v2_hash should unpin v3 and pin v2.
        store.pin_reviewed_hash(file, &v2_hash).unwrap();
        let list = store.list_versions(file).unwrap();
        assert!(!list.iter().find(|v| v.id == v1).unwrap().pinned_reviewed);
        assert!(list.iter().find(|v| v.id == v2).unwrap().pinned_reviewed);
        assert!(!list.iter().find(|v| v.id == v3).unwrap().pinned_reviewed);

        // Pinning an unknown hash must leave the existing pin untouched.
        store.pin_reviewed_hash(file, "nonexistent-hash").unwrap();
        let list = store.list_versions(file).unwrap();
        assert!(!list.iter().find(|v| v.id == v1).unwrap().pinned_reviewed);
        assert!(list.iter().find(|v| v.id == v2).unwrap().pinned_reviewed);
        assert!(!list.iter().find(|v| v.id == v3).unwrap().pinned_reviewed);
    }
}
