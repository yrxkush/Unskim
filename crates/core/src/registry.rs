use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::CoreError;
use crate::images::load_local_image_data_uri;
use crate::render::{LocalImageRef, MAX_PLAIN_TEXT_BYTES, RenderedDocument, render_document_bytes};

/// Opaque identifier for an opened file so UI commands never pass filesystem paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId(pub u64);

struct RegisteredFile {
    canonical_path: PathBuf,
    root_dir: PathBuf,
    base_dir: PathBuf,
    local_images: Vec<LocalImageRef>,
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

    /// Validates, canonicalizes, registers (deduplicated), and renders a Markdown file.
    /// For standalone files opened outside a watched folder, `allowed_root` is the file's
    /// parent directory for this session only.
    pub fn open_file(&mut self, path: &Path) -> Result<RenderedDocument, CoreError> {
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

        let total_len = metadata.len();
        let file = File::open(&canonical_path)?;
        let mut bytes = Vec::new();
        file.take(MAX_PLAIN_TEXT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        let truncated =
            (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES || total_len > MAX_PLAIN_TEXT_BYTES;
        if (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES {
            bytes.truncate(MAX_PLAIN_TEXT_BYTES as usize);
        }

        let file_name = canonical_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.md".to_string());

        let id = if let Some(&existing) = self.by_path.get(&canonical_path) {
            existing
        } else {
            let new_id = FileId(self.next_id);
            self.next_id += 1;
            self.by_path.insert(canonical_path.clone(), new_id);
            new_id
        };

        let doc = render_document_bytes(id.0, file_name, &bytes, total_len, truncated);

        self.by_id.insert(
            id,
            RegisteredFile {
                canonical_path,
                root_dir: base_dir.clone(),
                base_dir,
                local_images: doc.local_images.clone(),
            },
        );

        Ok(doc)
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
