use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use md_core::diff::InlineSpan;
use md_core::history::{HistoryStore, VersionMeta, VersionSource};
use md_core::writer::{SaveOutcome, atomic_write_if_hash_matches};
use md_core::{
    CoreError, Database, DiffLineKind, MAX_RENDER_BYTES, compute_diff, diff_stats,
    read_file_bytes_contained, scan_single_file,
};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareLineCell {
    pub line_no: Option<usize>,
    pub kind: DiffLineKind,
    pub text: String,
    pub spans: Vec<InlineSpan>,
    pub introduced_by_version_id: Option<i64>,
    pub hunk_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareCardData {
    pub version: VersionMeta,
    pub color_slot: u8,
    pub base_version_id: Option<i64>,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub hunk_count: usize,
    pub total_rows: usize,
    pub loaded_offset: usize,
    pub rows: Vec<CompareLineCell>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparePayload {
    pub file_id: i64,
    pub file_name: String,
    pub file_missing: bool,
    pub disk_hash: Option<String>,
    pub cards: Vec<CompareCardData>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SaveFileResponse {
    Saved {
        new_hash: String,
        byte_len: u64,
        backup_stored: bool,
    },
    Conflict {
        disk_hash: String,
        disk_content: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RestoreResult {
    Restored {
        new_hash: String,
        byte_len: u64,
        backup_stored: bool,
    },
    Conflict {
        disk_hash: String,
        disk_content: Option<String>,
    },
    NeedsConfirmRecreate,
}

/// Checks whether a watcher event's disk hash matches the hash our own app wrote.
/// Never ignores a target path for a time window (Change #3): if the disk hash differs,
/// clears the tracked entry and returns `false` so outside agent edits always record.
pub fn consume_if_self_write(
    last_app_written_hash: &mut HashMap<PathBuf, String>,
    canonical_path: &Path,
    disk_hash: &str,
) -> bool {
    match last_app_written_hash.get(canonical_path) {
        Some(expected) if expected == disk_hash => {
            last_app_written_hash.remove(canonical_path);
            true
        }
        Some(_) => {
            last_app_written_hash.remove(canonical_path);
            false
        }
        None => false,
    }
}

/// Records a baseline version for every indexed file that currently has zero versions in history.
/// Used on startup and when re-enabling history (Change #4).
#[cfg(test)]
pub fn backfill_missing_baselines(db: &Database, history: &mut HistoryStore) -> usize {
    if !history.is_enabled().unwrap_or(false) {
        return 0;
    }
    let Ok(targets) = db.list_all_indexed_targets() else {
        return 0;
    };
    let mut added = 0usize;
    for (target, is_clean) in targets {
        if history
            .has_versions_for_file(&target.canonical_path)
            .unwrap_or(true)
        {
            continue;
        }
        if let Ok(Some((_, bytes))) = read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            MAX_RENDER_BYTES as u64,
        ) && let Ok(res) =
            history.record_baseline_if_missing(&target.canonical_path, &bytes, is_clean)
            && res.version_id.is_some()
        {
            added += 1;
        }
    }
    added
}

/// Core save/restore persistence helper implementing Changes #1, #2, #3, and #5:
/// - No `force` flag: always checks `expected_hash`.
/// - Stores `previous_bytes` into `history` as `Outside` before overwriting (when enabled/healthy).
/// - Tracks `last_app_written_hash` (never TTL-ignores the target file).
/// - Advances the reviewed snapshot ONLY if the file had no unreviewed changes beforehand.
#[allow(clippy::too_many_arguments)]
pub fn write_and_sync_file(
    db: &Database,
    mut history: Option<&mut HistoryStore>,
    last_app_written_hash: &mut HashMap<PathBuf, String>,
    file_id: i64,
    project_id: i64,
    project_root: &Path,
    canonical_path: &Path,
    bytes: &[u8],
    expected_hash: Option<&str>,
    allow_create: bool,
) -> Result<(SaveFileResponse, Option<Vec<u8>>), CoreError> {
    let was_clean = db.is_file_clean(file_id).unwrap_or(false);
    let outcome = atomic_write_if_hash_matches(
        canonical_path,
        Some(project_root),
        bytes,
        expected_hash,
        allow_create,
        |_| {},
    )?;

    match outcome {
        SaveOutcome::Conflict {
            disk_hash,
            disk_content,
        } => Ok((
            SaveFileResponse::Conflict {
                disk_hash,
                disk_content,
            },
            None,
        )),
        SaveOutcome::Saved {
            new_hash,
            byte_len,
            saved_bytes,
            previous_bytes,
        } => {
            last_app_written_hash.insert(canonical_path.to_path_buf(), new_hash.clone());

            let mut backup_stored = false;
            if let Some(hist) = history.as_deref_mut()
                && hist.is_enabled().unwrap_or(false)
            {
                if let Some(prev) = &previous_bytes {
                    let prev_res =
                        hist.record_version(canonical_path, prev, VersionSource::Outside, false);
                    backup_stored = prev_res.is_ok();
                } else if !allow_create {
                    backup_stored = false;
                }
                let _ = hist.record_version(
                    canonical_path,
                    &saved_bytes,
                    VersionSource::App,
                    was_clean,
                );
            }

            // Refresh index metadata, search doc, and comments.
            let existing = db
                .find_existing_file_meta(project_id, canonical_path)
                .ok()
                .flatten();
            if let Ok(Some(entry)) =
                scan_single_file(project_root, canonical_path, existing.as_ref())
            {
                let _ = db.upsert_watched_file(project_id, &entry, false);
                let text = String::from_utf8_lossy(&saved_bytes);
                let _ = db.upsert_search_doc(file_id, &entry.file_name, &entry.rel_path, &text);
                let _ = db.reanchor_comments(file_id, &text);
            }

            // Change #5: update reviewed snapshot ONLY if the file had no unreviewed changes before.
            let updated_baseline = if was_clean {
                let _ = db.mark_read_with_snapshot(file_id, Some(&saved_bytes));
                if let Some(hist) = history {
                    let _ = hist.pin_reviewed_hash(canonical_path, &new_hash);
                }
                Some(saved_bytes)
            } else {
                if let Ok(Some(snapshot)) = db.get_snapshot(file_id) {
                    let (added, removed) = diff_stats(&snapshot, &saved_bytes);
                    let _ = db.set_file_diff_counts(file_id, added, removed);
                }
                None
            };

            Ok((
                SaveFileResponse::Saved {
                    new_hash,
                    byte_len,
                    backup_stored,
                },
                updated_baseline,
            ))
        }
    }
}

pub struct ComparePayloadRequest<'a> {
    pub file_id: i64,
    pub file_name: String,
    pub canonical_path: &'a Path,
    pub project_root: &'a Path,
    pub version_ids: &'a [i64],
    pub chunk_offset: usize,
    pub chunk_limit: usize,
}

/// Builds 2–5 side-by-side compare cards with `introducedByVersionId` gutter dots
/// and chunked row pagination (`chunk_offset`, `chunk_limit`).
pub fn build_compare_payload(
    history: &HistoryStore,
    req: ComparePayloadRequest<'_>,
) -> Result<ComparePayload, CoreError> {
    let ComparePayloadRequest {
        file_id,
        file_name,
        canonical_path,
        project_root,
        version_ids,
        chunk_offset,
        chunk_limit,
    } = req;
    let all_versions = history.list_versions(canonical_path)?;
    let by_id: HashMap<i64, VersionMeta> = all_versions.into_iter().map(|v| (v.id, v)).collect();

    let mut chosen: Vec<VersionMeta> = version_ids
        .iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .filter_map(|id| by_id.get(id).cloned())
        .collect();
    chosen.sort_by_key(|v| v.version_number);
    chosen.truncate(5);

    let (file_missing, disk_hash) = match read_file_bytes_contained(
        canonical_path,
        Some(project_root),
        true,
        MAX_RENDER_BYTES as u64,
    ) {
        Ok(Some((_, bytes))) => (false, Some(md_core::blake3_hex(&bytes))),
        Ok(None) => (false, None),
        Err(CoreError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => (true, None),
        Err(_) => (true, None),
    };

    let limit = chunk_limit.clamp(50, 2000);
    let mut cards: Vec<CompareCardData> = Vec::with_capacity(chosen.len());
    let mut prev_bytes: Option<Vec<u8>> = None;
    let mut prev_version_id: Option<i64> = None;
    // Track line text -> introducing version id across chosen cards (simple deterministic origin map).
    let mut line_origins: HashMap<String, i64> = HashMap::new();

    for (slot_idx, version) in chosen.into_iter().enumerate() {
        let bytes = history
            .get_version_bytes(canonical_path, version.id)?
            .unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        let color_slot = (slot_idx % 5) as u8;

        let (all_rows, added_lines, removed_lines, hunk_count) = match &prev_bytes {
            None => {
                let mut rows = Vec::new();
                for (i, line) in text.lines().enumerate() {
                    let owned = line.to_string();
                    line_origins.entry(owned.clone()).or_insert(version.id);
                    rows.push(CompareLineCell {
                        line_no: Some(i + 1),
                        kind: DiffLineKind::Equal,
                        text: owned,
                        spans: Vec::new(),
                        introduced_by_version_id: Some(version.id),
                        hunk_index: None,
                    });
                }
                (rows, 0, 0, 0)
            }
            Some(base) => {
                if let Some(diff) = compute_diff(base, &bytes) {
                    let mut rows = Vec::with_capacity(diff.lines.len());
                    for line in diff.lines {
                        let line_no = match line.kind {
                            DiffLineKind::Delete => line.old_line,
                            _ => line.new_line,
                        };
                        let intro = if line.kind == DiffLineKind::Insert {
                            line_origins.entry(line.text.clone()).or_insert(version.id);
                            Some(version.id)
                        } else {
                            line_origins.get(&line.text).copied().or(prev_version_id)
                        };
                        rows.push(CompareLineCell {
                            line_no,
                            kind: line.kind,
                            text: line.text,
                            spans: line.spans,
                            introduced_by_version_id: intro,
                            hunk_index: line.hunk_index,
                        });
                    }
                    (rows, diff.added_lines, diff.removed_lines, diff.hunk_count)
                } else {
                    (Vec::new(), 0, 0, 0)
                }
            }
        };

        let total_rows = all_rows.len();
        let start = chunk_offset.min(total_rows);
        let end = (start + limit).min(total_rows);
        let rows = all_rows[start..end].to_vec();
        let has_more = end < total_rows;

        cards.push(CompareCardData {
            version: version.clone(),
            color_slot,
            base_version_id: prev_version_id,
            added_lines,
            removed_lines,
            hunk_count,
            total_rows,
            loaded_offset: start,
            rows,
            has_more,
        });

        prev_version_id = Some(version.id);
        prev_bytes = Some(bytes);
    }

    Ok(ComparePayload {
        file_id,
        file_name,
        file_missing,
        disk_hash,
        cards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use md_core::scan_project;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TestDir(PathBuf);
    impl TestDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(1);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p =
                std::env::temp_dir().join(format!("md-compare-test-{}-{}", std::process::id(), id));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn setup_file(initial: &[u8]) -> (TestDir, Database, HistoryStore, i64, i64, PathBuf) {
        let dir = TestDir::new();
        let file = dir.path().join("note.md");
        std::fs::write(&file, initial).unwrap();
        let canon = std::fs::canonicalize(&file).unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        scan_project(&mut db, project.id).unwrap();
        let fid = db
            .find_file_id_by_path(project.id, &canon)
            .unwrap()
            .unwrap();
        db.mark_read_with_snapshot(fid, Some(initial)).unwrap();

        let mut history = HistoryStore::open_in_memory().unwrap();
        history
            .record_baseline_if_missing(&canon, initial, true)
            .unwrap();
        (dir, db, history, project.id, fid, canon)
    }

    #[test]
    fn change1_and_change2_stale_keep_mine_conflicts_and_backs_up_previous() {
        let (dir, db, mut history, pid, fid, canon) = setup_file(b"# V1\n");
        let h1 = md_core::blake3_hex(b"# V1\n");
        let mut self_writes = HashMap::new();

        // Agent edits to V2 outside the app.
        std::fs::write(&canon, b"# V2\n").unwrap();
        let h2 = md_core::blake3_hex(b"# V2\n");

        // Saving with h1 conflicts.
        let (resp1, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# Mine\n",
            Some(&h1),
            false,
        )
        .unwrap();
        assert!(matches!(resp1, SaveFileResponse::Conflict { disk_hash, .. } if disk_hash == h2));

        // Agent edits again to V3 before user clicks "Keep mine" with h2.
        std::fs::write(&canon, b"# V3\n").unwrap();
        let h3 = md_core::blake3_hex(b"# V3\n");

        let (resp2, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# Mine\n",
            Some(&h2),
            false,
        )
        .unwrap();
        assert!(matches!(resp2, SaveFileResponse::Conflict { disk_hash, .. } if disk_hash == h3));

        // Retrying with h3 succeeds AND backs up V3 in history before overwriting.
        let (resp3, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# Mine\n",
            Some(&h3),
            false,
        )
        .unwrap();
        assert!(matches!(
            resp3,
            SaveFileResponse::Saved {
                backup_stored: true,
                ..
            }
        ));
        let versions = history.list_versions(&canon).unwrap();
        let saved_contents: Vec<Vec<u8>> = versions
            .iter()
            .map(|v| history.get_version_bytes(&canon, v.id).unwrap().unwrap())
            .collect();
        assert!(saved_contents.contains(&b"# V3\n".to_vec()));
        assert!(saved_contents.contains(&b"# Mine\n".to_vec()));

        // Disabled history reports backup_stored: false.
        history.set_enabled(false).unwrap();
        let h_mine = md_core::blake3_hex(b"# Mine\n");
        let (resp4, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# Mine 2\n",
            Some(&h_mine),
            false,
        )
        .unwrap();
        assert!(matches!(
            resp4,
            SaveFileResponse::Saved {
                backup_stored: false,
                ..
            }
        ));
    }

    #[test]
    fn change3_self_write_detected_by_hash_not_time_window() {
        let mut self_writes = HashMap::new();
        let path = PathBuf::from("/tmp/example/doc.md");
        let h_app = md_core::blake3_hex(b"app content");
        let h_agent = md_core::blake3_hex(b"agent edit 10ms later");

        self_writes.insert(path.clone(), h_app.clone());
        // Different hash immediately after save is NOT suppressed.
        assert!(!consume_if_self_write(&mut self_writes, &path, &h_agent));

        // Matching hash IS recognized as our own write once, then cleared.
        self_writes.insert(path.clone(), h_app.clone());
        assert!(consume_if_self_write(&mut self_writes, &path, &h_app));
        assert!(!consume_if_self_write(&mut self_writes, &path, &h_app));

        // Temp file prefix is always ignored.
        assert!(md_core::watcher::is_editor_temp_path(Path::new(
            "/tmp/.md-edit-tmp-123-1"
        )));
        assert!(!md_core::watcher::is_editor_temp_path(Path::new(
            "/tmp/note.md"
        )));
    }

    #[test]
    fn change4_enabling_history_backfills_only_files_without_versions() {
        let (dir, mut db, mut history, _pid, _fid, canon) = setup_file(b"# Existing\n");
        let second = dir.path().join("second.md");
        std::fs::write(&second, b"# Second\n").unwrap();
        let canon2 = std::fs::canonicalize(&second).unwrap();
        let pid = db.list_project_records().unwrap()[0].id;
        scan_project(&mut db, pid).unwrap();

        // History starts with only `note.md`, not `second.md`.
        assert_eq!(history.list_versions(&canon).unwrap().len(), 1);
        assert_eq!(history.list_versions(&canon2).unwrap().len(), 0);

        let added = backfill_missing_baselines(&db, &mut history);
        assert_eq!(added, 1);
        assert_eq!(history.list_versions(&canon).unwrap().len(), 1);
        assert_eq!(history.list_versions(&canon2).unwrap().len(), 1);
    }

    #[test]
    fn change5_save_advances_snapshot_only_when_file_was_clean() {
        let (dir, mut db, mut history, pid, fid, canon) = setup_file(b"# V1\n");
        let mut self_writes = HashMap::new();
        let h1 = md_core::blake3_hex(b"# V1\n");

        // Clean save: snapshot updates to V2.
        let (_, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# V2\n",
            Some(&h1),
            false,
        )
        .unwrap();
        assert_eq!(db.get_snapshot(fid).unwrap().unwrap(), b"# V2\n");
        assert!(db.is_file_clean(fid).unwrap());

        // Outside unreviewed change arrives -> scan marks file changed while keeping V2 snapshot.
        std::fs::write(&canon, b"# V2 + agent\n").unwrap();
        scan_project(&mut db, pid).unwrap();
        assert!(!db.is_file_clean(fid).unwrap());
        let h_agent = md_core::blake3_hex(b"# V2 + agent\n");

        // App save while unreviewed changes exist MUST keep V2 snapshot intact.
        let (_, _) = write_and_sync_file(
            &db,
            Some(&mut history),
            &mut self_writes,
            fid,
            pid,
            dir.path(),
            &canon,
            b"# V2 + agent + mine\n",
            Some(&h_agent),
            false,
        )
        .unwrap();
        assert_eq!(db.get_snapshot(fid).unwrap().unwrap(), b"# V2\n");
        assert!(!db.is_file_clean(fid).unwrap());
    }
}
