use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::CoreError;
use crate::indexer::path_has_ignored_dir;
use crate::registry::is_markdown_path;

/// Default debounce interval per canonical path (300 ms).
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(300);

/// Prefix used for atomic editor save temp files so watchers ignore only temp files,
/// never the target Markdown file itself.
pub const EDITOR_TEMP_PREFIX: &str = ".md-edit-tmp-";

/// Returns true if `path`'s file name is an atomic-save temp file created by the editor.
pub fn is_editor_temp_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with(EDITOR_TEMP_PREFIX))
        .unwrap_or(false)
}

enum ControlMsg {
    SetTarget {
        target_path: PathBuf,
        parent_dir: PathBuf,
    },
    FsEvent(Vec<PathBuf>),
    Stop,
}

/// Watches the active file's parent directory (never the single file directly, so atomic
/// save-by-rename from editors and agents is detected) and debounces events per path.
pub struct SingleFileWatcher {
    watcher: RecommendedWatcher,
    watched_dir: Option<PathBuf>,
    tx: Sender<ControlMsg>,
    worker: Option<JoinHandle<()>>,
}

impl SingleFileWatcher {
    pub fn new<F>(debounce: Duration, mut on_settled: F) -> Result<Self, CoreError>
    where
        F: FnMut(PathBuf) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<ControlMsg>();
        let event_tx = tx.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if !is_relevant_kind(&event.kind) || event.paths.is_empty() {
                return;
            }
            let _ = event_tx.send(ControlMsg::FsEvent(event.paths));
        })
        .map_err(|err| CoreError::Watch(err.to_string()))?;

        let worker = thread::Builder::new()
            .name("file-watcher-debounce".to_string())
            .spawn(move || {
                let mut target_path: Option<PathBuf> = None;
                let mut parent_dir: Option<PathBuf> = None;
                let mut pending: HashMap<PathBuf, Instant> = HashMap::new();

                loop {
                    let next_timeout = pending
                        .values()
                        .min()
                        .map(|deadline| deadline.saturating_duration_since(Instant::now()));

                    let msg = match next_timeout {
                        Some(timeout) => match rx.recv_timeout(timeout) {
                            Ok(m) => Some(m),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        },
                        None => match rx.recv() {
                            Ok(m) => Some(m),
                            Err(_) => break,
                        },
                    };

                    match msg {
                        Some(ControlMsg::SetTarget {
                            target_path: next_target,
                            parent_dir: next_parent,
                        }) => {
                            target_path = Some(next_target);
                            parent_dir = Some(next_parent);
                            pending.clear();
                        }
                        Some(ControlMsg::FsEvent(paths)) => {
                            let (Some(target), Some(parent)) = (&target_path, &parent_dir) else {
                                continue;
                            };
                            let target_name = target.file_name();
                            for raw_path in paths {
                                if is_editor_temp_path(&raw_path) {
                                    continue;
                                }
                                let matches_exact = &raw_path == target;
                                if matches_exact {
                                    pending.insert(target.clone(), Instant::now() + debounce);
                                    continue;
                                }
                                // Skip canonicalize() for unrelated sibling files (e.g. build artifacts).
                                if raw_path.file_name() != target_name {
                                    continue;
                                }
                                let matches_in_parent = raw_path
                                    .parent()
                                    .and_then(|p| std::fs::canonicalize(p).ok())
                                    .as_deref()
                                    == Some(parent.as_path());
                                if matches_in_parent {
                                    pending.insert(target.clone(), Instant::now() + debounce);
                                }
                            }
                        }
                        Some(ControlMsg::Stop) => break,
                        None => {}
                    }

                    let now = Instant::now();
                    let ready: Vec<PathBuf> = pending
                        .iter()
                        .filter_map(|(path, deadline)| {
                            if *deadline <= now {
                                Some(path.clone())
                            } else {
                                None
                            }
                        })
                        .collect();

                    for path in ready {
                        pending.remove(&path);
                        on_settled(path);
                    }
                }
            })
            .map_err(|err| CoreError::Watch(err.to_string()))?;

        Ok(Self {
            watcher,
            watched_dir: None,
            tx,
            worker: Some(worker),
        })
    }

    /// Switches watching to `target_file`'s canonical parent directory.
    pub fn watch_file(&mut self, target_file: &Path) -> Result<(), CoreError> {
        let canonical_file = std::fs::canonicalize(target_file)?;
        let parent_dir = canonical_file
            .parent()
            .ok_or(CoreError::PathOutsideRoot)?
            .to_path_buf();
        let canonical_parent = std::fs::canonicalize(&parent_dir)?;

        if self.watched_dir.as_deref() != Some(canonical_parent.as_path()) {
            if let Some(old_dir) = self.watched_dir.take() {
                let _ = self.watcher.unwatch(&old_dir);
            }
            self.watcher
                .watch(&canonical_parent, RecursiveMode::NonRecursive)
                .map_err(|err| CoreError::Watch(err.to_string()))?;
            self.watched_dir = Some(canonical_parent.clone());
        }

        let _ = self.tx.send(ControlMsg::SetTarget {
            target_path: canonical_file,
            parent_dir: canonical_parent,
        });
        Ok(())
    }
}

impl Drop for SingleFileWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(ControlMsg::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn is_relevant_kind(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFsEvent {
    pub project_id: i64,
    pub path: PathBuf,
}

enum ProjectControlMsg {
    AddRoot { project_id: i64, root: PathBuf },
    RemoveRoot { project_id: i64 },
    FsEvent(Vec<PathBuf>),
    Stop,
}

/// Watches multiple non-muted project roots recursively, skips ignored directories and
/// non-Markdown files, and debounces events by 300 ms per canonical path.
pub struct ProjectWatcher {
    watcher: RecommendedWatcher,
    roots: HashMap<i64, PathBuf>,
    tx: Sender<ProjectControlMsg>,
    worker: Option<JoinHandle<()>>,
}

impl ProjectWatcher {
    pub fn new<F>(debounce: Duration, mut on_settled: F) -> Result<Self, CoreError>
    where
        F: FnMut(ProjectFsEvent) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<ProjectControlMsg>();
        let event_tx = tx.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if !is_relevant_kind(&event.kind) || event.paths.is_empty() {
                return;
            }
            let _ = event_tx.send(ProjectControlMsg::FsEvent(event.paths));
        })
        .map_err(|err| CoreError::Watch(err.to_string()))?;

        let worker = thread::Builder::new()
            .name("project-watcher-debounce".to_string())
            .spawn(move || {
                let mut roots: Vec<(i64, PathBuf)> = Vec::new();
                let mut pending: HashMap<(i64, PathBuf), Instant> = HashMap::new();

                loop {
                    let next_timeout = pending
                        .values()
                        .min()
                        .map(|deadline| deadline.saturating_duration_since(Instant::now()));

                    let msg = match next_timeout {
                        Some(timeout) => match rx.recv_timeout(timeout) {
                            Ok(m) => Some(m),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        },
                        None => match rx.recv() {
                            Ok(m) => Some(m),
                            Err(_) => break,
                        },
                    };

                    match msg {
                        Some(ProjectControlMsg::AddRoot { project_id, root }) => {
                            roots.retain(|(id, _)| *id != project_id);
                            roots.push((project_id, root));
                        }
                        Some(ProjectControlMsg::RemoveRoot { project_id }) => {
                            roots.retain(|(id, _)| *id != project_id);
                            pending.retain(|(id, _), _| *id != project_id);
                        }
                        Some(ProjectControlMsg::FsEvent(paths)) => {
                            for raw_path in paths {
                                if is_editor_temp_path(&raw_path) || !is_markdown_path(&raw_path) {
                                    continue;
                                }
                                // Skip ignored build/dependency directories before hitting disk with canonicalize().
                                if roots.iter().any(|(_, root)| {
                                    raw_path.starts_with(root)
                                        && path_has_ignored_dir(root, &raw_path)
                                }) {
                                    continue;
                                }
                                let canonical_path = std::fs::canonicalize(&raw_path)
                                    .unwrap_or_else(|_| {
                                        // File may have been deleted; canonicalize its parent when possible.
                                        match (raw_path.parent(), raw_path.file_name()) {
                                            (Some(parent), Some(name)) => {
                                                std::fs::canonicalize(parent)
                                                    .map(|cp| cp.join(name))
                                                    .unwrap_or_else(|_| raw_path.clone())
                                            }
                                            _ => raw_path.clone(),
                                        }
                                    });

                                for (project_id, root) in &roots {
                                    if canonical_path.starts_with(root)
                                        && !path_has_ignored_dir(root, &canonical_path)
                                    {
                                        pending.insert(
                                            (*project_id, canonical_path.clone()),
                                            Instant::now() + debounce,
                                        );
                                    }
                                }
                            }
                        }
                        Some(ProjectControlMsg::Stop) => break,
                        None => {}
                    }

                    let now = Instant::now();
                    let ready: Vec<(i64, PathBuf)> = pending
                        .iter()
                        .filter_map(|(key, deadline)| {
                            if *deadline <= now {
                                Some(key.clone())
                            } else {
                                None
                            }
                        })
                        .collect();

                    for (project_id, path) in ready {
                        pending.remove(&(project_id, path.clone()));
                        on_settled(ProjectFsEvent { project_id, path });
                    }
                }
            })
            .map_err(|err| CoreError::Watch(err.to_string()))?;

        Ok(Self {
            watcher,
            roots: HashMap::new(),
            tx,
            worker: Some(worker),
        })
    }

    pub fn add_root(&mut self, project_id: i64, root: &Path) -> Result<(), CoreError> {
        let canonical = std::fs::canonicalize(root)?;
        if let Some(old) = self.roots.insert(project_id, canonical.clone())
            && old != canonical
        {
            let _ = self.watcher.unwatch(&old);
        }
        self.watcher
            .watch(&canonical, RecursiveMode::Recursive)
            .map_err(|err| CoreError::Watch(err.to_string()))?;
        let _ = self.tx.send(ProjectControlMsg::AddRoot {
            project_id,
            root: canonical,
        });
        Ok(())
    }

    pub fn remove_root(&mut self, project_id: i64) {
        if let Some(old) = self.roots.remove(&project_id) {
            let _ = self.watcher.unwatch(&old);
        }
        let _ = self.tx.send(ProjectControlMsg::RemoveRoot { project_id });
    }
}

impl Drop for ProjectWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(ProjectControlMsg::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn detects_atomic_rename_and_debounces_burst_edits() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("note.md");
        fs::write(&target, "# Initial").unwrap();

        let (tx, rx) = mpsc::channel();
        let mut watcher = SingleFileWatcher::new(Duration::from_millis(120), move |p| {
            let _ = tx.send(p);
        })
        .unwrap();
        watcher.watch_file(&target).unwrap();

        // Simulate atomic save-by-rename burst.
        let tmp = dir.path().join(".note.md.tmp");
        fs::write(&tmp, "# Edit 1").unwrap();
        fs::rename(&tmp, &target).unwrap();
        fs::write(&tmp, "# Edit 2").unwrap();
        fs::rename(&tmp, &target).unwrap();

        let settled = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("watcher should fire after atomic rename");
        assert_eq!(settled, fs::canonicalize(&target).unwrap());
    }

    #[test]
    fn ignores_unrelated_sibling_files() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("target.md");
        let other = dir.path().join("other.md");
        fs::write(&target, "# Target").unwrap();
        fs::write(&other, "# Other").unwrap();

        let (tx, rx) = mpsc::channel();
        let mut watcher = SingleFileWatcher::new(Duration::from_millis(80), move |p| {
            let _ = tx.send(p);
        })
        .unwrap();
        watcher.watch_file(&target).unwrap();
        // Let macOS FSEvents finish emitting any initial setup event for `target` before writing `other`.
        thread::sleep(Duration::from_millis(250));
        while rx.try_recv().is_ok() {}

        fs::write(&other, "# Changed other").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(450)).is_err());
    }
}
