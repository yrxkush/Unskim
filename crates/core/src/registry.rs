use std::collections::HashMap;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::images::load_local_image_data_uri;
use crate::render::{LocalImageRef, MAX_PLAIN_TEXT_BYTES, RenderedDocument, render_document_bytes};

#[cfg(target_os = "macos")]
const MACOS_O_NONBLOCK: i32 = 0x0004;
#[cfg(target_os = "macos")]
const MACOS_O_NOFOLLOW: i32 = 0x0100;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Returns true when metadata refers to a symlink or (on Windows) any NTFS reparse point
/// such as a directory junction.
pub fn is_symlink_or_reparse_point(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_type().is_symlink()
            || (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Rejects reserved DOS/Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`,
/// `LPT1`–`LPT9`, with or without extensions) so opening untrusted links never hangs.
pub fn is_windows_reserved_device_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

/// Strips the Windows verbatim `\\?\` prefix for clean display and string comparisons
/// while preserving `\\?\UNC\server\share` as `\\server\share`.
pub fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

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
    constrain_to_root: bool,
    local_images: Vec<LocalImageRef>,
    fingerprint: Option<FileFingerprint>,
}

#[derive(Debug, Clone)]
pub struct OpenWithBytesResult {
    pub document: RenderedDocument,
    pub canonical_path: PathBuf,
    /// Raw file bytes when the document fits within `MAX_RENDER_BYTES` (single-read reuse).
    pub raw_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ReloadResult {
    Unchanged,
    Updated { document: RenderedDocument },
    Missing,
}

/// Opens a regular file without following a final symlink and without blocking on FIFOs.
/// Validates `is_file()` via `fstat` on the opened descriptor to prevent TOCTOU races.
pub fn open_regular_file_nofollow(path: &Path) -> Result<(File, Metadata), CoreError> {
    if is_windows_reserved_device_name(path) {
        return Err(CoreError::NotAFile);
    }
    let pre_meta = fs::symlink_metadata(path)?;
    if is_symlink_or_reparse_point(&pre_meta) {
        return Err(CoreError::PathOutsideRoot);
    }
    if !pre_meta.is_file() {
        return Err(CoreError::NotAFile);
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(MACOS_O_NOFOLLOW | MACOS_O_NONBLOCK);
    }
    let file = opts.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_symlink_or_reparse_point(&metadata) {
        return Err(CoreError::NotAFile);
    }
    Ok((file, metadata))
}

/// Canonicalizes `path`, enforces optional `allowed_root` containment and optional Markdown
/// extension check, then opens the resolved regular file using `open_regular_file_nofollow`.
pub fn open_contained_regular_file(
    path: &Path,
    allowed_root: Option<&Path>,
    require_markdown: bool,
) -> Result<(PathBuf, File, Metadata), CoreError> {
    let canonical_path = fs::canonicalize(path)?;
    if let Some(root) = allowed_root {
        let canonical_root = fs::canonicalize(root)?;
        if !canonical_path.starts_with(&canonical_root) {
            return Err(CoreError::PathOutsideRoot);
        }
    }
    let (file, metadata) = open_regular_file_nofollow(&canonical_path)?;
    if require_markdown && !is_markdown_path(&canonical_path) {
        return Err(CoreError::UnsupportedFileType);
    }
    Ok((canonical_path, file, metadata))
}

/// Reads a contained regular file up to `max_bytes`. Returns `Ok(None)` if the file exceeds
/// `max_bytes`; returns an error if missing, symlink-escaped, non-regular, or disallowed type.
pub fn read_file_bytes_contained(
    path: &Path,
    allowed_root: Option<&Path>,
    require_markdown: bool,
    max_bytes: u64,
) -> Result<Option<(PathBuf, Vec<u8>)>, CoreError> {
    let (canonical_path, file, metadata) =
        open_contained_regular_file(path, allowed_root, require_markdown)?;
    if metadata.len() > max_bytes {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity((metadata.len() as usize).min(max_bytes as usize));
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if (bytes.len() as u64) > max_bytes {
        return Ok(None);
    }
    Ok(Some((canonical_path, bytes)))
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
        self.register_path_with_root(path, None)
    }

    /// Validates, canonicalizes, checks optional `allowed_root` containment, and verifies the
    /// target is a regular Markdown file *before* inserting anything into the registry maps.
    pub fn register_path_with_root(
        &mut self,
        path: &Path,
        allowed_root: Option<&Path>,
    ) -> Result<FileId, CoreError> {
        let canonical_root = match allowed_root {
            Some(root) => Some(fs::canonicalize(root)?),
            None => None,
        };
        let (canonical_path, _file, _metadata) =
            open_contained_regular_file(path, canonical_root.as_deref(), true)?;

        let base_dir = canonical_path
            .parent()
            .ok_or(CoreError::PathOutsideRoot)?
            .to_path_buf();

        let id = self.get_or_insert_id(&canonical_path);
        match self.by_id.get_mut(&id) {
            Some(entry) => {
                if let Some(root) = canonical_root {
                    entry.root_dir = root;
                    entry.constrain_to_root = true;
                }
            }
            None => {
                let (root_dir, constrain_to_root) = match canonical_root {
                    Some(root) => (root, true),
                    None => (base_dir.clone(), false),
                };
                self.by_id.insert(
                    id,
                    RegisteredFile {
                        canonical_path,
                        root_dir,
                        base_dir,
                        constrain_to_root,
                        local_images: Vec::new(),
                        fingerprint: None,
                    },
                );
            }
        }
        Ok(id)
    }

    /// Opens, renders, and caches metadata/fingerprint for a file path, scoping local images
    /// strictly inside `allowed_root` (canonicalized, symlinks included).
    pub fn open_file_with_root(
        &mut self,
        path: &Path,
        allowed_root: &Path,
    ) -> Result<RenderedDocument, CoreError> {
        let id = self.register_path_with_root(path, Some(allowed_root))?;
        self.render_registered(id)
    }

    /// Single-read variant of `open_file_with_root` that also returns raw bytes when the file
    /// fits within `MAX_RENDER_BYTES`, avoiding duplicate disk reads for diffing and snapshots.
    pub fn open_file_with_root_and_bytes(
        &mut self,
        path: &Path,
        allowed_root: &Path,
    ) -> Result<OpenWithBytesResult, CoreError> {
        let id = self.register_path_with_root(path, Some(allowed_root))?;
        let (canonical_path, root_dir) = {
            let entry = self.by_id.get(&id).ok_or(CoreError::UnknownFileId(id.0))?;
            (entry.canonical_path.clone(), entry.root_dir.clone())
        };
        let (doc, fingerprint, raw_bytes) = read_and_render(id, &canonical_path, Some(&root_dir))?;
        if let Some(entry) = self.by_id.get_mut(&id) {
            entry.local_images = doc.local_images.clone();
            entry.fingerprint = Some(fingerprint);
        }
        Ok(OpenWithBytesResult {
            document: doc,
            canonical_path,
            raw_bytes,
        })
    }

    /// Opens, renders, and caches metadata/fingerprint for a file path.
    pub fn open_file(&mut self, path: &Path) -> Result<RenderedDocument, CoreError> {
        let id = self.register_path(path)?;
        self.render_registered(id)
    }

    /// Renders a previously registered `FileId` and updates its fingerprint and image slots.
    pub fn render_registered(&mut self, file_id: FileId) -> Result<RenderedDocument, CoreError> {
        let (canonical_path, allowed_root) = {
            let entry = self
                .by_id
                .get(&file_id)
                .ok_or(CoreError::UnknownFileId(file_id.0))?;
            let root = entry.constrain_to_root.then(|| entry.root_dir.clone());
            (entry.canonical_path.clone(), root)
        };

        let (doc, fingerprint, _raw) =
            read_and_render(file_id, &canonical_path, allowed_root.as_deref())?;
        if let Some(entry) = self.by_id.get_mut(&file_id) {
            entry.local_images = doc.local_images.clone();
            entry.fingerprint = Some(fingerprint);
        }
        Ok(doc)
    }

    /// Re-reads and re-renders only if file `(size, mtime)` changed and content hash differs.
    /// Reports `Missing` if the file was moved or deleted. Re-verifies containment if scoped.
    pub fn reload_if_changed(&mut self, file_id: FileId) -> Result<ReloadResult, CoreError> {
        let (result, _raw) = self.reload_if_changed_with_bytes(file_id, None)?;
        Ok(result)
    }

    /// Single-read reload helper that re-verifies optional `extra_root` containment and returns
    /// raw bytes when the document updated and fits within `MAX_RENDER_BYTES`.
    pub fn reload_if_changed_with_bytes(
        &mut self,
        file_id: FileId,
        extra_root: Option<&Path>,
    ) -> Result<(ReloadResult, Option<Vec<u8>>), CoreError> {
        let (canonical_path, allowed_root, previous) = {
            let entry = self
                .by_id
                .get(&file_id)
                .ok_or(CoreError::UnknownFileId(file_id.0))?;
            let root = match extra_root {
                Some(r) => Some(r.to_path_buf()),
                None => entry.constrain_to_root.then(|| entry.root_dir.clone()),
            };
            (
                entry.canonical_path.clone(),
                root,
                entry.fingerprint.clone(),
            )
        };

        let metadata = match fs::symlink_metadata(&canonical_path) {
            Ok(meta) if meta.file_type().is_file() => meta,
            Ok(meta) if meta.file_type().is_symlink() => {
                // Reject post-index symlink replacement outright.
                return Err(CoreError::PathOutsideRoot);
            }
            Ok(_) => return Ok((ReloadResult::Missing, None)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok((ReloadResult::Missing, None));
            }
            Err(err) => return Err(CoreError::Io(err)),
        };

        if let Some(root) = allowed_root.as_deref() {
            let re_canon = match fs::canonicalize(&canonical_path) {
                Ok(p) => p,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return Ok((ReloadResult::Missing, None));
                }
                Err(err) => return Err(CoreError::Io(err)),
            };
            let canon_root = fs::canonicalize(root)?;
            if !re_canon.starts_with(&canon_root) || !is_markdown_path(&re_canon) {
                return Err(CoreError::PathOutsideRoot);
            }
        }

        let (size, mtime_secs, mtime_nanos) = extract_stat(&metadata);
        if let Some(prev) = &previous
            && prev.size == size
            && prev.mtime_secs == mtime_secs
            && prev.mtime_nanos == mtime_nanos
        {
            return Ok((ReloadResult::Unchanged, None));
        }

        let (doc, fingerprint, raw_bytes) =
            read_and_render(file_id, &canonical_path, allowed_root.as_deref())?;
        if let Some(prev) = &previous
            && prev.size == fingerprint.size
            && prev.hash == fingerprint.hash
        {
            if let Some(entry) = self.by_id.get_mut(&file_id) {
                entry.fingerprint = Some(fingerprint);
            }
            return Ok((ReloadResult::Unchanged, None));
        }

        if let Some(entry) = self.by_id.get_mut(&file_id) {
            entry.local_images = doc.local_images.clone();
            entry.fingerprint = Some(fingerprint);
        }
        Ok((ReloadResult::Updated { document: doc }, raw_bytes))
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
    allowed_root: Option<&Path>,
) -> Result<(RenderedDocument, FileFingerprint, Option<Vec<u8>>), CoreError> {
    let (resolved_path, file, metadata) =
        open_contained_regular_file(canonical_path, allowed_root, true)?;

    let (total_len, mtime_secs, mtime_nanos) = extract_stat(&metadata);
    let mut bytes = Vec::new();
    file.take(MAX_PLAIN_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let truncated = (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES || total_len > MAX_PLAIN_TEXT_BYTES;
    if (bytes.len() as u64) > MAX_PLAIN_TEXT_BYTES {
        bytes.truncate(MAX_PLAIN_TEXT_BYTES as usize);
    }

    let hash = blake3::hash(&bytes).to_hex().to_string();
    let file_name = resolved_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.md".to_string());

    let doc = render_document_bytes(file_id.0, file_name, &bytes, total_len, truncated);
    let raw_bytes = if doc.mode == crate::render::RenderMode::Markdown && !truncated {
        Some(bytes)
    } else {
        None
    };
    let fingerprint = FileFingerprint {
        size: total_len,
        mtime_secs,
        mtime_nanos,
        hash,
    };
    Ok((doc, fingerprint, raw_bytes))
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

    #[test]
    fn detects_windows_reserved_names_and_strips_verbatim_prefix() {
        assert!(is_windows_reserved_device_name(Path::new("CON")));
        assert!(is_windows_reserved_device_name(Path::new("nul.md")));
        assert!(is_windows_reserved_device_name(Path::new("COM1.txt")));
        assert!(is_windows_reserved_device_name(Path::new("lpt9")));
        assert!(!is_windows_reserved_device_name(Path::new("config.md")));
        assert!(!is_windows_reserved_device_name(Path::new("COM10.md")));
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\Users\dev\plan.md"),
            r"C:\Users\dev\plan.md"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\plan.md"),
            r"\\server\share\plan.md"
        );
        assert_eq!(
            strip_windows_verbatim_prefix("/Users/dev/plan.md"),
            "/Users/dev/plan.md"
        );
    }
}
