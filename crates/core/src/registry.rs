use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::images::load_local_image_data_uri;
use crate::render::{LocalImageRef, MAX_PLAIN_TEXT_BYTES, RenderedDocument, render_document_bytes};

/// Opaque identifier for an opened file so UI commands never pass filesystem paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    size: u64,
    mtime_secs: i64,
    mtime_nanos: u32,
    hash: String,
}

struct RegisteredFile {
    canonical_path: PathBuf,
    root_dir: PathBuf,
    base_dir: PathBuf,
    local_images: Vec<LocalImageRef>,
    fingerprint: Option<FileFingerprint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ReloadResult {
    Unchanged,
    Updated { document: RenderedDocument },
    Missing,
}

/// Session-scoped in-memory registry mapping opaque `FileId`s to canonical file paths.
pub struct FileRegistry {
    next_id: u64,
    by_id: HashMap<FileId, RegisteredFile>,
    by_path: HashMap<PathBuf, FileId>,
}

impl Default for FileRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FileRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            by_id: HashMap::new(),
            by_path: HashMap::new(),
        }
    }

    /// Validates, canonicalizes, and registers a Markdown file path without rendering it yet.
    /// Useful for cold-start `RunEvent::Opened` queues before the UI is ready.
    pub fn register_path(&mut self, path: &Path) -> Result<FileId, CoreError> {
        let canonical_path = fs::canonicalize(path)?;
        let metadata = fs::metadata(&canonical_path)?;
        if !metadata.is_file() {
            return Err(CoreError::NotAFile);
        }
        if !is_markdown_path(&canonical_path) {
            return Err(CoreError::UnsupportedFileType);
        }

        let base_dir = canonical_path
            .parent()
            .ok_or(CoreError::PathOutsideRoot)?
            .to_path_buf();

        let id = self.get_or_insert_id(&canonical_path);
        self.by_id.entry(id).or_insert_with(|| RegisteredFile {
            canonical_path,
            root_dir: base_dir.clone(),
            base_dir,
            local_images: Vec::new(),
            fingerprint: None,
        });
        Ok(id)
    }

    /// Opens, renders, and caches metadata/fingerprint for a file path, scoping local images
    /// strictly inside `allowed_root` (canonicalized, symlinks included).
    pub fn open_file_with_root(
        &mut self,
        path: &Path,
        allowed_root: &Path,
    ) -> Result<RenderedDocument, CoreError> {
        let canonical_root = fs::canonicalize(allowed_root)?;
        let id = self.register_path(path)?;
        if let Some(entry) = self.by_id.get_mut(&id) {
            if !entry.canonical_path.starts_with(&canonical_root) {
                return Err(CoreError::PathOutsideRoot);
            }
            entry.root_dir = canonical_root;
        }
        self.render_registered(id)
    }

    /// Opens, renders, and caches metadata/fingerprint for a file path.
    pub fn open_file(&mut self, path: &Path) -> Result<RenderedDocument, CoreError> {
        let id = self.register_path(path)?;
        self.render_registered(id)
    }

    /// Renders a previously registered `FileId` and updates its fingerprint and image slots.
    pub fn render_registered(&mut self, file_id: FileId) -> Result<RenderedDocument, CoreError> {
        let canonical_path = self
            .by_id
            .get(&file_id)
            .ok_or(CoreError::UnknownFileId(file_id.0))?
            .canonical_path
            .clone();

        let (doc, fingerprint) = read_and_render(file_id, &canonical_path)?;
        if let Some(entry) = self.by_id.get_mut(&file_id) {
            entry.local_images = doc.local_images.clone();
            entry.fingerprint = Some(fingerprint);
        }
        Ok(doc)
    }

    /// Re-reads and re-renders only if file `(size, mtime)` changed and content hash differs.
    /// Reports `Missing` if the file was moved or deleted.
    pub fn reload_if_changed(&mut self, file_id: FileId) -> Result<ReloadResult, CoreError> {
        let (canonical_path, previous) = {
            let entry = self
                .by_id
                .get(&file_id)
                .ok_or(CoreError::UnknownFileId(file_id.0))?;
            (entry.canonical_path.clone(), entry.fingerprint.clone())
        };

        let metadata = match fs::metadata(&canonical_path) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(ReloadResult::Missing),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ReloadResult::Missing);
            }
            Err(err) => return Err(CoreError::Io(err)),
        };

        let (size, mtime_secs, mtime_nanos) = extract_stat(&metadata);
        if let Some(prev) = &previous
            && prev.size == size
            && prev.mtime_secs == mtime_secs
            && prev.mtime_nanos == mtime_nanos
        {
            return Ok(ReloadResult::Unchanged);
        }

        let (doc, fingerprint) = read_and_render(file_id, &canonical_path)?;
        if let Some(prev) = &previous
            && prev.size == fingerprint.size
            && prev.hash == fingerprint.hash
        {
            if let Some(entry) = self.by_id.get_mut(&file_id) {
                entry.fingerprint = Some(fingerprint);
            }
            return Ok(ReloadResult::Unchanged);
        }

        if let Some(entry) = self.by_id.get_mut(&file_id) {
            entry.local_images = doc.local_images.clone();
            entry.fingerprint = Some(fingerprint);
        }
        Ok(ReloadResult::Updated { document: doc })
    }

    /// Returns an owned lookup handle so image I/O can run outside a registry mutex.
    pub fn local_image_target(
        &self,
        file_id: FileId,
        image_id: usize,
    ) -> Result<LocalImageTarget, CoreError> {
        let entry = self
            .by_id
            .get(&file_id)
            .ok_or(CoreError::UnknownFileId(file_id.0))?;
        let image_ref = entry
            .local_images
            .iter()
            .find(|img| img.id == image_id)
            .ok_or(CoreError::UnknownImageId(image_id))?;

        Ok(LocalImageTarget {
            root_dir: entry.root_dir.clone(),
            base_dir: entry.base_dir.clone(),
            rel_path: image_ref.rel_path.clone(),
        })
    }

    /// Loads a previously registered local image for `file_id` as a validated `data:` URI.
    pub fn read_local_image(&self, file_id: FileId, image_id: usize) -> Result<String, CoreError> {
        self.local_image_target(file_id, image_id)?.load_data_uri()
    }

    pub fn canonical_path(&self, file_id: FileId) -> Option<&Path> {
        self.by_id
            .get(&file_id)
            .map(|entry| entry.canonical_path.as_path())
    }

    fn get_or_insert_id(&mut self, canonical_path: &Path) -> FileId {
        if let Some(&existing) = self.by_path.get(canonical_path) {
            existing
        } else {
            let new_id = FileId(self.next_id);
            self.next_id += 1;
            self.by_path.insert(canonical_path.to_path_buf(), new_id);
            new_id
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalImageTarget {
    root_dir: PathBuf,
    base_dir: PathBuf,
    rel_path: String,
}

impl LocalImageTarget {
    pub fn load_data_uri(&self) -> Result<String, CoreError> {
        load_local_image_data_uri(&self.root_dir, &self.base_dir, &self.rel_path)
    }
}

pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdx"))
        .unwrap_or(false)
}

fn read_and_render(
    file_id: FileId,
    canonical_path: &Path,
) -> Result<(RenderedDocument, FileFingerprint), CoreError> {
    let metadata = fs::metadata(canonical_path)?;
    if !metadata.is_file() {
        return Err(CoreError::NotAFile);
    }

    let (total_len, mtime_secs, mtime_nanos) = extract_stat(&metadata);
    let file = File::open(canonical_path)?;
    let mut bytes = Vec::new();
    file.take(MAX_PLAIN_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let truncated = (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES || total_len > MAX_PLAIN_TEXT_BYTES;
    if (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES {
        bytes.truncate(MAX_PLAIN_TEXT_BYTES as usize);
    }

    let hash = blake3::hash(&bytes).to_hex().to_string();
    let file_name = canonical_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.md".to_string());

    let doc = render_document_bytes(file_id.0, file_name, &bytes, total_len, truncated);
    let fingerprint = FileFingerprint {
        size: total_len,
        mtime_secs,
        mtime_nanos,
        hash,
    };
    Ok((doc, fingerprint))
}

fn extract_stat(metadata: &Metadata) -> (u64, i64, u32) {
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
    use tempfile::TempDir;

    #[test]
    fn reload_detects_change_and_missing_and_skips_unchanged() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("doc.md");
        fs::write(&file, "# One").unwrap();

        let mut registry = FileRegistry::new();
        let doc = registry.open_file(&file).unwrap();
        let id = FileId(doc.file_id);

        assert!(matches!(
            registry.reload_if_changed(id).unwrap(),
            ReloadResult::Unchanged
        ));

        fs::write(&file, "# Two (changed)").unwrap();
        match registry.reload_if_changed(id).unwrap() {
            ReloadResult::Updated { document } => {
                assert!(document.html.contains("Two (changed)"));
            }
            other => panic!("expected Updated, got {other:?}"),
        }

        fs::remove_file(&file).unwrap();
        assert!(matches!(
            registry.reload_if_changed(id).unwrap(),
            ReloadResult::Missing
        ));
    }

    #[test]
    fn rejects_directory_and_non_markdown_paths() {
        let dir = TempDir::new().unwrap();
        let txt = dir.path().join("notes.txt");
        fs::write(&txt, "hello").unwrap();

        let mut registry = FileRegistry::new();
        assert!(matches!(
            registry.register_path(dir.path()),
            Err(CoreError::NotAFile)
        ));
        assert!(matches!(
            registry.register_path(&txt),
            Err(CoreError::UnsupportedFileType)
        ));
    }
}
