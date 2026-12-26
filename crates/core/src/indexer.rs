use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use ignore::WalkBuilder;

use crate::CoreError;
use crate::db::{Database, ExistingFileMeta, ScanStats, ScannedEntry};
use crate::registry::{is_markdown_path, open_regular_file_nofollow};

/// Upper bound on bytes hashed per file during indexing so sparse/enormous files cannot stall scans.
const MAX_HASH_BYTES: u64 = 32 * 1024 * 1024;

/// Directories always skipped when walking or watching a project root.
pub const IGNORED_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".venv",
    "vendor",
];

pub fn is_ignored_dir_name(name: &OsStr) -> bool {
    let Some(text) = name.to_str() else {
        return false;
    };
    IGNORED_DIRS.contains(&text)
}

/// Returns true if any component strictly below `root` matches `IGNORED_DIRS`.
pub fn path_has_ignored_dir(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    rel.components().any(|component| match component {
        Component::Normal(name) => is_ignored_dir_name(name),
        _ => false,
    })
}

/// Walks `project_root` without hiding dotfiles or gitignored files (agent notes often live
/// there), while always pruning `IGNORED_DIRS`. Skips re-hashing unchanged `(size, mtime)` files.
pub fn collect_scan_entries(
    project_root: &Path,
    existing: &HashMap<PathBuf, ExistingFileMeta>,
) -> Result<Vec<ScannedEntry>, CoreError> {
    let canonical_root = fs::canonicalize(project_root)?;
    let root_for_filter = canonical_root.clone();

    let walker = WalkBuilder::new(&canonical_root)
        .hidden(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .ignore(false)
        .parents(false)
        .follow_links(false)
        .filter_entry(move |entry| {
            if entry.path() == root_for_filter {
                return true;
            }
            if entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                return !is_ignored_dir_name(entry.file_name());
            }
            true
        })
        .build();

    let mut entries = Vec::new();
    for result in walker {
        let Ok(dir_entry) = result else {
            continue;
        };
        let path = dir_entry.path();
        if !dir_entry
            .file_type()
            .map(|ft| ft.is_file())
            .unwrap_or(false)
        {
            continue;
        }
        if !is_markdown_path(path) {
            continue;
        }
        if path_has_ignored_dir(&canonical_root, path) {
            continue;
        }

        if let Ok(Some(scanned)) = build_scanned_entry(&canonical_root, path, existing.get(path)) {
            entries.push(scanned);
        }
    }

    Ok(entries)
}

/// Scans a single file inside `project_root` (used by the multi-folder watcher on settle).
pub fn scan_single_file(
    project_root: &Path,
    file_path: &Path,
    existing: Option<&ExistingFileMeta>,
) -> Result<Option<ScannedEntry>, CoreError> {
    let canonical_root = fs::canonicalize(project_root)?;
    let canonical_file = match fs::canonicalize(file_path) {
        Ok(p) => p,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(CoreError::Io(err)),
    };
    if !canonical_file.starts_with(&canonical_root) {
        return Ok(None);
    }
    if path_has_ignored_dir(&canonical_root, &canonical_file) {
        return Ok(None);
    }
    if !is_markdown_path(&canonical_file) {
        return Ok(None);
    }

    build_scanned_entry(&canonical_root, &canonical_file, existing)
}

/// Runs a complete scan and single-transaction DB commit for `project_id`.
/// First scan marks everything discovered as read, and marks `initial_scan_completed = 1`
/// only once the transaction commits cleanly.
pub fn scan_project(db: &mut Database, project_id: i64) -> Result<ScanStats, CoreError> {
    let Some(project) = db.get_project(project_id)? else {
        return Ok(ScanStats::default());
    };
    let existing = db.existing_files_map(project_id)?;
    let entries = collect_scan_entries(&project.root, &existing)?;
    let mark_all_read = !project.initial_scan_completed;
    let (stats, changed_for_diff) = db.apply_scan_batch_with_existing(
        project_id,
        &existing,
        &entries,
        mark_all_read,
        true,
        mark_all_read,
    )?;
    for changed_path in changed_for_diff {
        if let Ok(Some(file_id)) = db.find_file_id_by_path(project_id, &changed_path)
            && let Ok(Some(snapshot)) = db.get_snapshot(file_id)
            && let Ok(Some((_, current_bytes))) = crate::registry::read_file_bytes_contained(
                &changed_path,
                Some(&project.root),
                true,
                crate::render::MAX_RENDER_BYTES as u64,
            )
        {
            let (added, removed) = crate::diff::diff_stats(&snapshot, &current_bytes);
            let _ = db.set_file_diff_counts(file_id, added, removed);
        }
    }
    Ok(stats)
}

/// Streams a BLAKE3 hash using a fixed 64 KB buffer (capped at `MAX_HASH_BYTES`) so huge or
/// sparse files cannot stall scans. Uses `O_NOFOLLOW | O_NONBLOCK` + `fstat` on macOS.
pub fn hash_file_streaming(path: &Path) -> Result<String, CoreError> {
    let (file, metadata) = open_regular_file_nofollow(path)?;
    let total_size = metadata.len();
    let mut reader = BufReader::with_capacity(64 * 1024, file.take(MAX_HASH_BYTES));
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if total_size > MAX_HASH_BYTES {
        hasher.update(&total_size.to_le_bytes());
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn build_scanned_entry(
    canonical_root: &Path,
    path: &Path,
    existing: Option<&ExistingFileMeta>,
) -> Result<Option<ScannedEntry>, CoreError> {
    // Use symlink_metadata so symlinks are never followed during scanning.
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => m,
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(CoreError::Io(err)),
    };

    let (size, mtime_secs, mtime_nanos) = stat_parts(&metadata);
    let current_hash = if let Some(prev) = existing
        && !prev.missing
        && prev.size == size
        && prev.mtime_secs == mtime_secs
        && prev.mtime_nanos == mtime_nanos
    {
        prev.current_hash.clone()
    } else {
        hash_file_streaming(path)?
    };

    let rel_path = path
        .strip_prefix(canonical_root)
        .unwrap_or(path)
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.md".to_string());

    Ok(Some(ScannedEntry {
        canonical_path: path.to_path_buf(),
        rel_path,
        file_name,
        size,
        mtime_secs,
        mtime_nanos,
        current_hash,
    }))
}

fn stat_parts(metadata: &Metadata) -> (u64, i64, u32) {
    let size = metadata.len();
    let (mtime_secs, mtime_nanos) = match metadata.modified() {
        Ok(time) => match time.duration_since(UNIX_EPOCH) {
            Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
            Err(err) => {
                let d = err.duration();
                (-(d.as_secs() as i64), d.subsec_nanos())
            }
        },
        Err(_) => (0, 0),
    };
    (size, mtime_secs, mtime_nanos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::FileStatus;
    use tempfile::TempDir;

    #[test]
    fn initial_scan_marks_read_includes_hidden_and_prunes_ignored_dirs() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        fs::create_dir_all(root.join(".claude").join("plans")).unwrap();
        fs::create_dir_all(root.join("node_modules").join("pkg")).unwrap();
        fs::create_dir_all(root.join("target").join("debug")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();

        fs::write(root.join("README.md"), "# Root").unwrap();
        fs::write(
            root.join(".claude").join("plans").join("plan.md"),
            "# Agent Plan",
        )
        .unwrap();
        fs::write(root.join(".gitignore"), ".claude/\n").unwrap();
        fs::write(
            root.join("node_modules").join("pkg").join("ignored.md"),
            "# Skip",
        )
        .unwrap();
        fs::write(root.join("target").join("debug").join("skip.md"), "# Skip").unwrap();
        fs::write(root.join(".git").join("skip.md"), "# Skip").unwrap();
        fs::write(root.join("notes.txt"), "not markdown").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, created) = db.add_or_get_project(root).unwrap();
        assert!(created);

        let stats = scan_project(&mut db, project.id).unwrap();
        assert_eq!(stats.total_seen, 2);
        assert!(db.list_inbox().unwrap().is_empty());

        let files = db.list_project_files(project.id).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.status == FileStatus::Read));

        // Add a new file and edit an existing one after initial scan.
        fs::write(root.join("new.md"), "# Brand new").unwrap();
        fs::write(root.join("README.md"), "# Root updated").unwrap();

        let stats2 = scan_project(&mut db, project.id).unwrap();
        assert_eq!(stats2.added, 1);
        assert_eq!(stats2.updated, 1);

        let inbox = db.list_inbox().unwrap();
        assert_eq!(inbox.len(), 2);
        assert!(
            inbox
                .iter()
                .any(|f| f.file_name == "new.md" && f.status == FileStatus::Unread)
        );
        assert!(
            inbox
                .iter()
                .any(|f| f.file_name == "README.md" && f.status == FileStatus::Changed)
        );

        // Delete new.md and rescan: should disappear from inbox.
        fs::remove_file(root.join("new.md")).unwrap();
        let stats3 = scan_project(&mut db, project.id).unwrap();
        assert_eq!(stats3.marked_missing, 1);
        let inbox2 = db.list_inbox().unwrap();
        assert_eq!(inbox2.len(), 1);
        assert_eq!(inbox2[0].file_name, "README.md");
    }

    #[test]
    fn mute_hides_project_from_inbox_and_mark_read_persists() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("a.md"), "# A").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        scan_project(&mut db, project.id).unwrap();

        fs::write(dir.path().join("b.md"), "# B").unwrap();
        scan_project(&mut db, project.id).unwrap();
        assert_eq!(db.list_inbox().unwrap().len(), 1);

        db.set_project_muted(project.id, true).unwrap();
        assert!(db.list_inbox().unwrap().is_empty());

        db.set_project_muted(project.id, false).unwrap();
        let b_id = db.list_inbox().unwrap()[0].id;
        db.mark_read(b_id).unwrap();
        assert!(db.list_inbox().unwrap().is_empty());

        db.mark_unread(b_id).unwrap();
        assert_eq!(db.list_inbox().unwrap()[0].status, FileStatus::Unread);
    }

    #[test]
    fn demo_flow_saves_snapshot_and_records_diff_counts_on_change() {
        let dir = TempDir::new().unwrap();
        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(dir.path()).unwrap();
        scan_project(&mut db, project.id).unwrap();

        let plan = dir.path().join("plan.md");
        let v1 = b"# Plan: add login\n- add a users table\n";
        fs::write(&plan, v1).unwrap();
        scan_project(&mut db, project.id).unwrap();

        let inbox = db.list_inbox().unwrap();
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox[0].status, FileStatus::Unread);
        let plan_id = inbox[0].id;

        // Opening marks read and stores snapshot v1.
        db.mark_read_with_snapshot(plan_id, Some(v1)).unwrap();
        assert!(db.list_inbox().unwrap().is_empty());

        // Agent appends one line.
        let v2 = b"# Plan: add login\n- add a users table\n- also drop the old users table\n";
        fs::write(&plan, v2).unwrap();
        scan_project(&mut db, project.id).unwrap();

        let inbox2 = db.list_inbox().unwrap();
        assert_eq!(inbox2.len(), 1);
        assert_eq!(inbox2[0].status, FileStatus::Changed);
        assert_eq!(inbox2[0].diff_added, 1);
        assert_eq!(inbox2[0].diff_removed, 0);

        let snap = db.get_snapshot(plan_id).unwrap().unwrap();
        let d = crate::diff::compute_diff(&snap, v2).unwrap();
        assert_eq!(d.lines[2].text, "- also drop the old users table");
        assert_eq!(d.hunk_count, 1);
    }
}
