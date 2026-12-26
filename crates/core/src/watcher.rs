use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::CoreError;

/// Default debounce interval per canonical path (300 ms).
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(300);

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
                                let matches_exact = &raw_path == target;
                                let matches_canon = std::fs::canonicalize(&raw_path)
                                    .map(|p| &p == target)
                                    .unwrap_or(false);
                                // Handle save-by-rename where the event reports target filename
                                // inside the watched parent directory.
                                let matches_in_parent = raw_path.file_name() == target_name
                                    && raw_path
                                        .parent()
                                        .and_then(|p| std::fs::canonicalize(p).ok())
                                        .as_deref()
                                        == Some(parent.as_path());
                                if matches_exact || matches_canon || matches_in_parent {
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

        fs::write(&other, "# Changed other").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(450)).is_err());
    }
}
