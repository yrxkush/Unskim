use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use md_core::{
    FolderSkipReason, check_folder_conflict, discover_child_projects, folder_display_name,
};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderImportCandidate {
    pub id: u64,
    pub name: String,
    pub has_markdown: bool,
    pub preselected: bool,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverProjectsResponse {
    pub batch_id: u64,
    pub parent_name: String,
    pub candidates: Vec<FolderImportCandidate>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressPayload {
    pub status: &'static str,
    pub index: usize,
    pub total: usize,
    pub current_name: Option<String>,
    pub added: usize,
    pub skipped: usize,
    pub failed: usize,
    pub skipped_details: Vec<ImportIssue>,
    pub failed_details: Vec<ImportIssue>,
    pub can_retry: bool,
}

type PendingDiscovery = (u64, HashMap<u64, (String, PathBuf)>);

#[derive(Debug, Default)]
pub struct ImportQueueState {
    next_batch_id: u64,
    next_candidate_id: u64,
    pending_discovery: Option<PendingDiscovery>,
    pending: VecDeque<(String, PathBuf)>,
    running: bool,
    processed: usize,
    total: usize,
    added: usize,
    skipped: usize,
    failed: usize,
    skipped_details: Vec<ImportIssue>,
    failed_details: Vec<ImportIssue>,
    failed_entries: Vec<(String, PathBuf)>,
}

impl ImportQueueState {
    pub fn store_discovery(
        &mut self,
        parent_name: String,
        discovered: Vec<(PathBuf, String, bool)>,
        existing_roots: &[(PathBuf, String)],
    ) -> DiscoverProjectsResponse {
        self.next_batch_id = self.next_batch_id.wrapping_add(1);
        let batch_id = self.next_batch_id;
        let mut map = HashMap::with_capacity(discovered.len());
        let mut candidates = Vec::with_capacity(discovered.len());

        for (path, name, has_markdown) in discovered {
            self.next_candidate_id = self.next_candidate_id.wrapping_add(1);
            let id = self.next_candidate_id;
            let skip_reason =
                check_folder_conflict(&path, existing_roots, &[]).map(FolderSkipReason::message);
            let preselected = skip_reason.is_none() && has_markdown;
            map.insert(id, (name.clone(), path));
            candidates.push(FolderImportCandidate {
                id,
                name,
                has_markdown,
                preselected,
                skip_reason,
            });
        }

        self.pending_discovery = Some((batch_id, map));
        DiscoverProjectsResponse {
            batch_id,
            parent_name,
            candidates,
        }
    }

    pub fn take_discovered_paths(
        &mut self,
        batch_id: u64,
        candidate_ids: &[u64],
    ) -> Result<Vec<(String, PathBuf)>, String> {
        let Some((stored_batch_id, mut map)) = self.pending_discovery.take() else {
            return Err("No folder selection is active. Pick a parent folder again.".to_string());
        };
        if stored_batch_id != batch_id {
            // Put back only if caller sent an outdated batchId? Better to drop stale reference.
            return Err("That folder list expired. Pick a parent folder again.".to_string());
        }
        let mut out = Vec::with_capacity(candidate_ids.len());
        let mut seen = std::collections::HashSet::with_capacity(candidate_ids.len());
        for id in candidate_ids {
            if !seen.insert(*id) {
                continue;
            }
            if let Some(entry) = map.remove(id) {
                out.push(entry);
            }
        }
        Ok(out)
    }

    pub fn clear_discovery(&mut self) {
        self.pending_discovery = None;
    }

    /// Enqueues folders for sequential import. Returns `true` if caller should spawn the worker.
    pub fn enqueue(&mut self, items: Vec<(String, PathBuf)>, cancel_flag: &AtomicBool) -> bool {
        if items.is_empty() {
            return false;
        }
        if self.running {
            self.total += items.len();
            self.pending.extend(items);
            return false;
        }

        cancel_flag.store(false, Ordering::SeqCst);
        self.running = true;
        self.processed = 0;
        self.total = items.len();
        self.added = 0;
        self.skipped = 0;
        self.failed = 0;
        self.skipped_details.clear();
        self.failed_details.clear();
        self.failed_entries.clear();
        self.pending = items.into();
        true
    }

    pub fn take_failed_for_retry(&mut self) -> Vec<(String, PathBuf)> {
        if self.running {
            return Vec::new();
        }
        std::mem::take(&mut self.failed_entries)
    }

    pub fn pop_next(&mut self) -> Option<(usize, usize, String, PathBuf)> {
        let (name, path) = self.pending.pop_front()?;
        let index = self.processed + 1;
        let total = self.total;
        Some((index, total, name, path))
    }

    pub fn running_snapshot(&self, index: usize, current_name: String) -> ImportProgressPayload {
        ImportProgressPayload {
            status: "running",
            index,
            total: self.total,
            current_name: Some(current_name),
            added: self.added,
            skipped: self.skipped,
            failed: self.failed,
            skipped_details: Vec::new(),
            failed_details: Vec::new(),
            can_retry: false,
        }
    }

    pub fn record_added(&mut self) {
        self.processed += 1;
        self.added += 1;
    }

    pub fn record_skipped(&mut self, name: String, reason: String) {
        self.processed += 1;
        self.skipped += 1;
        self.skipped_details.push(ImportIssue { name, reason });
    }

    pub fn record_failed(&mut self, name: String, path: PathBuf, reason: String) {
        self.processed += 1;
        self.failed += 1;
        self.failed_details.push(ImportIssue {
            name: name.clone(),
            reason,
        });
        self.failed_entries.push((name, path));
    }

    pub fn finish(&mut self, cancelled: bool) -> ImportProgressPayload {
        self.running = false;
        self.pending.clear();
        ImportProgressPayload {
            status: if cancelled { "cancelled" } else { "done" },
            index: self.processed,
            total: self.total,
            current_name: None,
            added: self.added,
            skipped: self.skipped,
            failed: self.failed,
            skipped_details: self.skipped_details.clone(),
            failed_details: self.failed_details.clone(),
            can_retry: !self.failed_entries.is_empty(),
        }
    }
}

pub enum ImportItemOutcome {
    Added,
    Skipped(String),
    Failed(String),
}

pub fn discover_parent_candidates(
    parent_path: &Path,
    existing_roots: &[(PathBuf, String)],
    queue: &mut ImportQueueState,
) -> Result<DiscoverProjectsResponse, String> {
    let canonical = std::fs::canonicalize(parent_path)
        .map_err(|err| format!("Could not open folder: {err}"))?;
    if !canonical.is_dir() {
        return Err("Selected item is not a folder. Pick a folder.".to_string());
    }
    let parent_name = folder_display_name(&canonical);
    let discovered = discover_child_projects(&canonical)
        .map_err(|err| format!("Could not read subfolders in '{parent_name}': {err}"))?;
    Ok(queue.store_discovery(parent_name, discovered, existing_roots))
}

/// Runs the sequential import loop on the calling thread until the queue drains or `cancel_flag`
/// is set. Emits progress snapshots before each folder and once at completion/cancellation.
pub fn run_import_loop<P, E>(
    queue: &Arc<Mutex<ImportQueueState>>,
    cancel_flag: &Arc<AtomicBool>,
    mut process_item: P,
    mut emit_progress: E,
) -> ImportProgressPayload
where
    P: FnMut(&str, &Path) -> ImportItemOutcome,
    E: FnMut(ImportProgressPayload),
{
    let mut cancelled = false;
    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }

        let next = {
            let Ok(mut guard) = queue.lock() else {
                break;
            };
            let Some((index, _total, name, path)) = guard.pop_next() else {
                break;
            };
            let snapshot = guard.running_snapshot(index, name.clone());
            (name, path, snapshot)
        };

        let (name, path, snapshot) = next;
        emit_progress(snapshot);

        let outcome = process_item(&name, &path);

        if let Ok(mut guard) = queue.lock() {
            match outcome {
                ImportItemOutcome::Added => guard.record_added(),
                ImportItemOutcome::Skipped(reason) => guard.record_skipped(name, reason),
                ImportItemOutcome::Failed(reason) => guard.record_failed(name, path, reason),
            }
        }
    }

    let final_payload = match queue.lock() {
        Ok(mut guard) => guard.finish(cancelled),
        Err(_) => ImportProgressPayload {
            status: "cancelled",
            index: 0,
            total: 0,
            current_name: None,
            added: 0,
            skipped: 0,
            failed: 0,
            skipped_details: Vec::new(),
            failed_details: Vec::new(),
            can_retry: false,
        },
    };
    emit_progress(final_payload.clone());
    final_payload
}

pub fn spawn_import_worker<P, E>(
    queue: Arc<Mutex<ImportQueueState>>,
    cancel_flag: Arc<AtomicBool>,
    process_item: P,
    emit_progress: E,
) -> Result<thread::JoinHandle<ImportProgressPayload>, String>
where
    P: FnMut(&str, &Path) -> ImportItemOutcome + Send + 'static,
    E: FnMut(ImportProgressPayload) + Send + 'static,
{
    thread::Builder::new()
        .name("import-queue".to_string())
        .spawn(move || run_import_loop(&queue, &cancel_flag, process_item, emit_progress))
        .map_err(|err| format!("Could not start folder import: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use md_core::{Database, collect_scan_entries};
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;
    use std::sync::atomic::AtomicU64;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> std::io::Result<Self> {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("md-import-queue-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path)?;
            Ok(Self { path })
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn queue_discovers_preselects_and_skips_duplicates_and_nested() {
        let parent = TempDir::new().unwrap();
        let canonical_parent = fs::canonicalize(parent.path()).unwrap();

        let with_md = canonical_parent.join("alpha");
        let without_md = canonical_parent.join("beta");
        let existing_dir = canonical_parent.join("gamma");
        let child_of_existing = canonical_parent.join("delta");
        let nested_parent = canonical_parent.join("epsilon");
        let nested_existing = nested_parent.join("sub");
        let ignored = canonical_parent.join("node_modules");

        for dir in [
            &with_md,
            &without_md,
            &existing_dir,
            &child_of_existing,
            &nested_existing,
            &ignored,
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(with_md.join("notes.md"), "# Alpha").unwrap();
        fs::write(without_md.join("notes.txt"), "plain").unwrap();
        fs::write(existing_dir.join("notes.md"), "# Gamma").unwrap();
        fs::write(ignored.join("README.md"), "# Ignored").unwrap();

        let existing_roots = vec![
            (existing_dir.clone(), "gamma".to_string()),
            (child_of_existing.join("inner"), "inner".to_string()),
            (nested_existing.clone(), "sub".to_string()),
        ];

        // Also test a child folder that lives inside an existing project.
        let inside_existing = existing_dir.join("nested-child");
        fs::create_dir_all(&inside_existing).unwrap();
        assert!(
            check_folder_conflict(&inside_existing, &existing_roots, &[]).is_some(),
            "child inside existing project should be flagged"
        );

        let mut queue = ImportQueueState::default();
        let response = discover_parent_candidates(&canonical_parent, &existing_roots, &mut queue)
            .expect("discovery should succeed");

        assert!(
            response.candidates.iter().all(|c| c.name != "node_modules"),
            "ignored dir should be omitted"
        );

        let alpha = response
            .candidates
            .iter()
            .find(|c| c.name == "alpha")
            .unwrap();
        assert!(alpha.has_markdown);
        assert!(alpha.preselected);
        assert!(alpha.skip_reason.is_none());

        let beta = response
            .candidates
            .iter()
            .find(|c| c.name == "beta")
            .unwrap();
        assert!(!beta.has_markdown);
        assert!(!beta.preselected);
        assert!(beta.skip_reason.is_none());

        let gamma = response
            .candidates
            .iter()
            .find(|c| c.name == "gamma")
            .unwrap();
        assert!(!gamma.preselected);
        assert_eq!(gamma.skip_reason.as_deref(), Some("Already added"));

        let delta = response
            .candidates
            .iter()
            .find(|c| c.name == "delta")
            .unwrap();
        assert!(!delta.preselected);
        assert!(
            delta
                .skip_reason
                .as_deref()
                .unwrap_or("")
                .contains("Contains existing project")
        );

        let epsilon = response
            .candidates
            .iter()
            .find(|c| c.name == "epsilon")
            .unwrap();
        assert!(!epsilon.preselected);
        assert!(
            epsilon
                .skip_reason
                .as_deref()
                .unwrap_or("")
                .contains("Contains existing project")
        );

        // Consuming valid batch returns only chosen paths and clears batch.
        let picked = queue
            .take_discovered_paths(response.batch_id, &[alpha.id, beta.id, alpha.id])
            .unwrap();
        assert_eq!(picked.len(), 2);
        assert!(
            queue
                .take_discovered_paths(response.batch_id, &[alpha.id])
                .is_err()
        );
    }

    #[test]
    fn queue_runs_sequentially_supports_cancel_and_retry() {
        let queue = Arc::new(Mutex::new(ImportQueueState::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let events = Rc::new(RefCell::new(Vec::<ImportProgressPayload>::new()));
        let order = Rc::new(RefCell::new(Vec::<String>::new()));

        let items = vec![
            ("one".to_string(), PathBuf::from("/tmp/one")),
            ("two".to_string(), PathBuf::from("/tmp/two")),
            ("three".to_string(), PathBuf::from("/tmp/three")),
        ];
        assert!(queue.lock().unwrap().enqueue(items, &cancel));

        let events_ref = events.clone();
        let order_ref = order.clone();
        let done = run_import_loop(
            &queue,
            &cancel,
            move |name, _| {
                order_ref.borrow_mut().push(name.to_string());
                match name {
                    "one" => ImportItemOutcome::Added,
                    "two" => ImportItemOutcome::Skipped("Already added".to_string()),
                    _ => ImportItemOutcome::Failed("Permission denied".to_string()),
                }
            },
            move |payload| events_ref.borrow_mut().push(payload),
        );

        assert_eq!(*order.borrow(), vec!["one", "two", "three"]);
        assert_eq!(done.status, "done");
        assert_eq!(done.added, 1);
        assert_eq!(done.skipped, 1);
        assert_eq!(done.failed, 1);
        assert!(done.can_retry);
        assert_eq!(events.borrow()[0].index, 1);
        assert_eq!(events.borrow()[0].total, 3);
        assert_eq!(events.borrow()[0].current_name.as_deref(), Some("one"));

        // Retry only re-queues the failed item.
        let retry_items = queue.lock().unwrap().take_failed_for_retry();
        assert_eq!(retry_items.len(), 1);
        assert_eq!(retry_items[0].0, "three");
        assert!(queue.lock().unwrap().enqueue(retry_items, &cancel));
        let retry_done = run_import_loop(&queue, &cancel, |_, _| ImportItemOutcome::Added, |_| {});
        assert_eq!(retry_done.status, "done");
        assert_eq!(retry_done.added, 1);
        assert_eq!(retry_done.failed, 0);
        assert!(!retry_done.can_retry);

        // Cancel stops before the next folder starts.
        let more = vec![
            ("a".to_string(), PathBuf::from("/tmp/a")),
            ("b".to_string(), PathBuf::from("/tmp/b")),
            ("c".to_string(), PathBuf::from("/tmp/c")),
        ];
        assert!(queue.lock().unwrap().enqueue(more, &cancel));
        let cancel_clone = cancel.clone();
        let cancelled = run_import_loop(
            &queue,
            &cancel,
            move |name, _| {
                if name == "a" {
                    cancel_clone.store(true, Ordering::SeqCst);
                }
                ImportItemOutcome::Added
            },
            |_| {},
        );
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.added, 1);
        assert_eq!(cancelled.index, 1);
        assert_eq!(cancelled.total, 3);
    }

    #[test]
    fn imports_20_folders_including_one_with_5000_markdown_files_all_read() {
        let base = TempDir::new().unwrap();
        let db_path = base.path().join("test.sqlite");
        let db = Arc::new(Mutex::new(Database::open(&db_path).unwrap()));

        let mut items = Vec::with_capacity(20);
        for i in 0..20 {
            let folder = base.path().join(format!("proj-{i:02}"));
            fs::create_dir_all(&folder).unwrap();
            let count = if i == 10 { 5_000 } else { 3 };
            for j in 0..count {
                let subdir = if i == 10 {
                    folder.join(format!("bucket-{:02}", j % 20))
                } else {
                    folder.clone()
                };
                fs::create_dir_all(&subdir).unwrap();
                fs::write(
                    subdir.join(format!("doc-{j:04}.md")),
                    format!("# Project {i} Doc {j}\nBody.\n"),
                )
                .unwrap();
            }
            items.push((format!("proj-{i:02}"), folder));
        }

        let queue = Arc::new(Mutex::new(ImportQueueState::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(queue.lock().unwrap().enqueue(items, &cancel));

        let db_worker = db.clone();
        let progress_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let progress_worker = progress_count.clone();
        let handle = spawn_import_worker(
            queue,
            cancel,
            move |_, path| {
                let canonical = match fs::canonicalize(path) {
                    Ok(p) => p,
                    Err(err) => return ImportItemOutcome::Failed(err.to_string()),
                };
                let existing = db_worker
                    .lock()
                    .unwrap()
                    .list_project_records()
                    .unwrap()
                    .into_iter()
                    .map(|p| (p.root, p.name))
                    .collect::<Vec<_>>();
                if let Some(reason) = check_folder_conflict(&canonical, &existing, &[]) {
                    return ImportItemOutcome::Skipped(reason.message());
                }
                let (record, created) = db_worker
                    .lock()
                    .unwrap()
                    .add_or_get_project(&canonical)
                    .unwrap();
                if !created {
                    return ImportItemOutcome::Skipped("Already added".to_string());
                }
                let entries = collect_scan_entries(&record.root, &HashMap::new()).unwrap();
                db_worker
                    .lock()
                    .unwrap()
                    .apply_scan_batch_with_existing(
                        record.id,
                        &HashMap::new(),
                        &entries,
                        true,
                        true,
                        true,
                    )
                    .unwrap();
                ImportItemOutcome::Added
            },
            move |_| {
                progress_worker.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();

        let summary = handle.join().unwrap();
        assert_eq!(summary.status, "done");
        assert_eq!(summary.added, 20);
        assert_eq!(summary.skipped, 0);
        assert_eq!(summary.failed, 0);
        assert_eq!(progress_count.load(Ordering::SeqCst), 21);

        let guard = db.lock().unwrap();
        let projects = guard.list_projects().unwrap();
        assert_eq!(projects.len(), 20);
        let total_files: usize = projects.iter().map(|p| p.total_count).sum();
        let total_unread: usize = projects.iter().map(|p| p.unread_count).sum();
        let total_changed: usize = projects.iter().map(|p| p.changed_count).sum();
        assert_eq!(total_files, 19 * 3 + 5_000);
        assert_eq!(total_unread, 0, "first scan must mark all files read");
        assert_eq!(total_changed, 0, "first scan must mark all files read");
        let big = projects.iter().find(|p| p.name == "proj-10").unwrap();
        assert_eq!(big.total_count, 5_000);
        assert!(big.initial_scan_completed);
    }
}
