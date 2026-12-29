use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::registry::{is_markdown_path, is_symlink_or_reparse_point, open_contained_regular_file};
use crate::render::MAX_RENDER_BYTES;
use crate::watcher::EDITOR_TEMP_PREFIX;

#[cfg(target_os = "macos")]
const MACOS_O_NOFOLLOW: i32 = 0x0100;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

const READ_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    Lf,
    Crlf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EditableSource {
    pub content: String,
    pub hash: String,
    pub line_ending: LineEnding,
    pub trailing_newline: bool,
    pub byte_len: u64,
    pub read_only: bool,
    pub read_only_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SaveOutcome {
    Saved {
        new_hash: String,
        byte_len: u64,
        saved_bytes: Vec<u8>,
        previous_bytes: Option<Vec<u8>>,
    },
    Conflict {
        disk_hash: String,
        disk_content: Option<String>,
    },
}

struct TempFileGuard<'a> {
    path: &'a Path,
    active: bool,
}

impl<'a> TempFileGuard<'a> {
    fn new(path: &'a Path) -> Self {
        Self { path, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_file(self.path);
        }
    }
}

fn read_only_source(
    content: String,
    hash: String,
    line_ending: LineEnding,
    trailing_newline: bool,
    byte_len: u64,
    reason: &str,
) -> EditableSource {
    EditableSource {
        content,
        hash,
        line_ending,
        trailing_newline,
        byte_len,
        read_only: true,
        read_only_reason: Some(reason.to_string()),
    }
}

fn normalize_line_endings_for_preview(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn count_line_endings(bytes: &[u8]) -> (usize, usize, usize) {
    let mut crlf_count = 0usize;
    let mut lf_only_count = 0usize;
    let mut cr_only_count = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    crlf_count += 1;
                    i += 2;
                } else {
                    cr_only_count += 1;
                    i += 1;
                }
            }
            b'\n' => {
                lf_only_count += 1;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    (crlf_count, lf_only_count, cr_only_count)
}

/// Loads a Markdown file into an editor-ready representation while preserving its exact
/// newline style and final-newline state. Files over 2 MB, invalid UTF-8, or mixed/bare-CR
/// line endings are returned as read-only with an explicit reason.
pub fn load_editable_source(
    path: &Path,
    allowed_root: Option<&Path>,
) -> Result<EditableSource, CoreError> {
    let (_canonical_path, file, metadata) = open_contained_regular_file(path, allowed_root, true)?;

    let meta_len = metadata.len();
    if meta_len > MAX_RENDER_BYTES as u64 {
        return Ok(read_only_source(
            String::new(),
            String::new(),
            LineEnding::Lf,
            false,
            meta_len,
            "File is over 2 MB (read-only).",
        ));
    }

    let mut bytes = Vec::with_capacity(meta_len as usize);
    file.take(MAX_RENDER_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;

    if bytes.len() > MAX_RENDER_BYTES {
        return Ok(read_only_source(
            String::new(),
            String::new(),
            LineEnding::Lf,
            false,
            meta_len.max(bytes.len() as u64),
            "File is over 2 MB (read-only).",
        ));
    }

    let byte_len = bytes.len() as u64;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let trailing_newline = bytes.ends_with(b"\n");

    let text = match std::str::from_utf8(&bytes) {
        Ok(valid) => valid,
        Err(_) => {
            let lossy = String::from_utf8_lossy(&bytes);
            let preview = normalize_line_endings_for_preview(&lossy);
            return Ok(read_only_source(
                preview,
                hash,
                LineEnding::Lf,
                trailing_newline,
                byte_len,
                "File is not valid UTF-8 (read-only).",
            ));
        }
    };

    let (crlf_count, lf_only_count, cr_only_count) = count_line_endings(&bytes);
    if (crlf_count > 0 && lf_only_count > 0) || cr_only_count > 0 {
        let line_ending = if crlf_count > lf_only_count {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        };
        let preview = normalize_line_endings_for_preview(text);
        return Ok(read_only_source(
            preview,
            hash,
            line_ending,
            trailing_newline,
            byte_len,
            "File has mixed line endings (read-only).",
        ));
    }

    let line_ending = if crlf_count > 0 {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    };
    let content = match line_ending {
        LineEnding::Crlf => text.replace("\r\n", "\n"),
        LineEnding::Lf => text.to_string(),
    };

    Ok(EditableSource {
        content,
        hash,
        line_ending,
        trailing_newline,
        byte_len,
        read_only: false,
        read_only_reason: None,
    })
}

/// Converts normalized editor text back into on-disk bytes matching `line_ending`.
/// `load_editable_source` retains the exact trailing newline inside `content`, so round-tripping
/// unmodified content is byte-for-byte identical while intentional additions or removals of a
/// final newline are preserved. Any pasted `\r\n` or bare `\r` is normalized to the target
/// `line_ending` so saves cannot accidentally introduce mixed/bare-CR endings.
pub fn reconstruct_bytes(
    content: &str,
    line_ending: LineEnding,
    trailing_newline: bool,
) -> Vec<u8> {
    let _ = trailing_newline;
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let output = match line_ending {
        LineEnding::Lf => normalized,
        LineEnding::Crlf => normalized.replace('\n', "\r\n"),
    };
    output.into_bytes()
}

fn read_existing_hash_and_bytes(
    file: &mut File,
    hint_len: u64,
) -> Result<(String, Option<Vec<u8>>), CoreError> {
    let mut hasher = blake3::Hasher::new();
    let mut retained = if hint_len <= MAX_RENDER_BYTES as u64 {
        Some(Vec::with_capacity(hint_len as usize))
    } else {
        None
    };
    let mut buf = [0u8; READ_CHUNK_BYTES];

    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        let chunk = &buf[..read];
        hasher.update(chunk);
        if let Some(vec) = retained.as_mut() {
            if vec.len() + read <= MAX_RENDER_BYTES {
                vec.extend_from_slice(chunk);
            } else {
                retained = None;
            }
        }
    }

    Ok((hasher.finalize().to_hex().to_string(), retained))
}

fn open_temp_file(parent_dir: &Path) -> Result<(PathBuf, File), CoreError> {
    let pid = std::process::id();
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent_dir.join(format!("{EDITOR_TEMP_PREFIX}{pid}-{seq}"));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        #[cfg(target_os = "macos")]
        {
            opts.custom_flags(MACOS_O_NOFOLLOW);
        }
    }
    let file = opts.open(&tmp_path)?;
    Ok((tmp_path, file))
}

fn atomic_replace_file(
    tmp_path: &Path,
    target_path: &Path,
    target_existed: bool,
) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use std::thread;
        use std::time::Duration;

        const ERROR_ACCESS_DENIED: i32 = 5;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        const REPLACEFILE_WRITE_THROUGH: u32 = 0x00000001;

        unsafe extern "system" {
            fn ReplaceFileW(
                lp_replaced_file_name: *const u16,
                lp_replacement_file_name: *const u16,
                lp_backup_file_name: *const u16,
                dw_replace_flags: u32,
                lp_exclude: *mut core::ffi::c_void,
                lp_reserved: *mut core::ffi::c_void,
            ) -> i32;
        }

        let target_w: Vec<u16> = target_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let tmp_w: Vec<u16> = tmp_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // Retry briefly on transient Defender / editor sharing locks; never truncate in place.
        let mut last_err = None;
        for attempt in 0..5u32 {
            let res = if target_existed {
                let ok = unsafe {
                    ReplaceFileW(
                        target_w.as_ptr(),
                        tmp_w.as_ptr(),
                        std::ptr::null(),
                        REPLACEFILE_WRITE_THROUGH,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                };
                if ok != 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            } else {
                fs::rename(tmp_path, target_path)
            };
            match res {
                Ok(()) => return Ok(()),
                Err(err) => {
                    let retryable = matches!(
                        err.raw_os_error(),
                        Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED)
                    );
                    last_err = Some(err);
                    if !retryable || attempt == 4 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(25 * (attempt as u64 + 1)));
                }
            }
        }
        Err(last_err.unwrap_or_else(|| std::io::Error::other("ReplaceFileW failed")))
    }
    #[cfg(not(windows))]
    {
        let _ = target_existed;
        fs::rename(tmp_path, target_path)
    }
}

/// Atomically writes `bytes` to `path` only when the on-disk file matches `expected_hash`.
/// Never follows symlinks or NTFS reparse points, never exposes a force bypass, preserves
/// existing file permissions, writes via a sibling `.md-edit-tmp-*` file, and removes that
/// temp file on any failure.
pub fn atomic_write_if_hash_matches<F>(
    path: &Path,
    allowed_root: Option<&Path>,
    bytes: &[u8],
    expected_hash: Option<&str>,
    allow_create: bool,
    on_temp_created: F,
) -> Result<SaveOutcome, CoreError>
where
    F: FnOnce(&Path),
{
    let canonical_root = match allowed_root {
        Some(root) => Some(fs::canonicalize(root)?),
        None => None,
    };

    let (target_path, canonical_parent, existing_perms, previous_bytes, target_existed) =
        match fs::symlink_metadata(path) {
            Ok(meta) if is_symlink_or_reparse_point(&meta) => {
                return Err(CoreError::PathOutsideRoot);
            }
            Ok(meta) if !meta.file_type().is_file() => {
                return Err(CoreError::NotAFile);
            }
            Ok(_) => {
                let (canonical_path, mut file, metadata) =
                    open_contained_regular_file(path, canonical_root.as_deref(), true)?;
                let (disk_hash, prev_bytes) =
                    read_existing_hash_and_bytes(&mut file, metadata.len())?;
                drop(file);

                if expected_hash != Some(disk_hash.as_str()) {
                    let disk_content = prev_bytes
                        .as_deref()
                        .and_then(|raw| std::str::from_utf8(raw).ok())
                        .map(normalize_line_endings_for_preview);
                    return Ok(SaveOutcome::Conflict {
                        disk_hash,
                        disk_content,
                    });
                }

                let parent = canonical_path
                    .parent()
                    .ok_or(CoreError::PathOutsideRoot)?
                    .to_path_buf();
                (
                    canonical_path,
                    parent,
                    Some(metadata.permissions()),
                    prev_bytes,
                    true,
                )
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                if !allow_create {
                    return Err(CoreError::Io(err));
                }
                if !is_markdown_path(path) {
                    return Err(CoreError::UnsupportedFileType);
                }
                let raw_parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                let canonical_parent = fs::canonicalize(raw_parent)?;
                let file_name = path.file_name().ok_or(CoreError::PathOutsideRoot)?;
                let target_path = canonical_parent.join(file_name);
                if let Some(root) = canonical_root.as_deref()
                    && !target_path.starts_with(root)
                {
                    return Err(CoreError::PathOutsideRoot);
                }
                if fs::symlink_metadata(&target_path)
                    .map(|m| is_symlink_or_reparse_point(&m))
                    .unwrap_or(false)
                {
                    return Err(CoreError::PathOutsideRoot);
                }
                (target_path, canonical_parent, None, None, false)
            }
            Err(err) => return Err(CoreError::Io(err)),
        };

    let (tmp_path, mut tmp_file) = open_temp_file(&canonical_parent)?;
    let mut guard = TempFileGuard::new(&tmp_path);
    on_temp_created(&tmp_path);

    tmp_file.write_all(bytes)?;
    tmp_file.sync_all()?;
    if let Some(perms) = existing_perms {
        tmp_file.set_permissions(perms)?;
    }
    drop(tmp_file);

    atomic_replace_file(&tmp_path, &target_path, target_existed)?;
    guard.disarm();

    if let Ok(dir) = File::open(&canonical_parent) {
        let _ = dir.sync_all();
    }

    let new_hash = blake3::hash(bytes).to_hex().to_string();
    Ok(SaveOutcome::Saved {
        new_hash,
        byte_len: bytes.len() as u64,
        saved_bytes: bytes.to_vec(),
        previous_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use tempfile::TempDir;

    fn hash_hex(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    fn count_temp_files(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(EDITOR_TEMP_PREFIX)
            })
            .count()
    }

    #[test]
    fn round_trip_preserves_line_endings_trailing_newline_and_permissions() {
        let dir = TempDir::new().unwrap();
        let cases: &[(&str, &[u8], LineEnding, bool)] = &[
            ("lf_with_nl.md", b"# Title\nline 2\n", LineEnding::Lf, true),
            ("lf_no_nl.md", b"# Title\nline 2", LineEnding::Lf, false),
            (
                "crlf_with_nl.md",
                b"# Title\r\nline 2\r\n",
                LineEnding::Crlf,
                true,
            ),
            (
                "crlf_no_nl.md",
                b"# Title\r\nline 2",
                LineEnding::Crlf,
                false,
            ),
        ];

        for (name, initial, expected_ending, expected_trailing) in cases {
            let file = dir.path().join(name);
            fs::write(&file, initial).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
            }

            let src = load_editable_source(&file, Some(dir.path())).unwrap();
            assert!(!src.read_only, "{name} should be editable");
            assert_eq!(src.line_ending, *expected_ending, "{name} line ending");
            assert_eq!(
                src.trailing_newline, *expected_trailing,
                "{name} trailing newline"
            );
            assert!(!src.content.contains('\r'), "{name} content normalized");

            let unchanged = reconstruct_bytes(&src.content, src.line_ending, src.trailing_newline);
            assert_eq!(unchanged, *initial, "{name} unchanged round-trip");

            let edited = format!("{}!", src.content);
            let saved_input = reconstruct_bytes(&edited, src.line_ending, src.trailing_newline);
            let temp_seen = Cell::new(false);
            let outcome = atomic_write_if_hash_matches(
                &file,
                Some(dir.path()),
                &saved_input,
                Some(&src.hash),
                false,
                |tmp| {
                    assert!(
                        tmp.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with(EDITOR_TEMP_PREFIX)
                    );
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let tmp_mode = fs::metadata(tmp).unwrap().permissions().mode() & 0o777;
                        assert_eq!(tmp_mode, 0o600, "{name} temp file must start as 0600");
                    }
                    temp_seen.set(true);
                },
            )
            .unwrap();
            assert!(temp_seen.get());
            match outcome {
                SaveOutcome::Saved {
                    new_hash,
                    byte_len,
                    saved_bytes,
                    previous_bytes,
                } => {
                    assert_eq!(new_hash, hash_hex(&saved_input));
                    assert_eq!(byte_len, saved_input.len() as u64);
                    assert_eq!(saved_bytes, saved_input);
                    assert_eq!(previous_bytes.as_deref(), Some(*initial));
                }
                other => panic!("{name}: expected Saved, got {other:?}"),
            }

            let on_disk = fs::read(&file).unwrap();
            assert_eq!(on_disk, saved_input, "{name} disk content");
            assert_eq!(count_temp_files(dir.path()), 0, "{name} temp cleanup");

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o640, "{name} permissions preserved");
            }
        }
        assert_eq!(
            reconstruct_bytes("a\r\nb\rc\n", LineEnding::Lf, true),
            b"a\nb\nc\n"
        );
        assert_eq!(
            reconstruct_bytes("a\r\nb\rc", LineEnding::Crlf, false),
            b"a\r\nb\r\nc"
        );
    }

    #[test]
    fn conflict_and_stale_keep_mine_rechecks_disk_hash() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("note.md");
        let v1 = b"version 1\n";
        let v2 = b"version 2\n";
        let v3 = b"version 3\n";
        let mine = b"my edit\n";

        fs::write(&file, v1).unwrap();
        let src = load_editable_source(&file, Some(dir.path())).unwrap();
        assert_eq!(src.hash, hash_hex(v1));

        // Passing None while file exists must conflict without overwriting.
        match atomic_write_if_hash_matches(&file, Some(dir.path()), mine, None, false, |_| {})
            .unwrap()
        {
            SaveOutcome::Conflict {
                disk_hash,
                disk_content,
            } => {
                assert_eq!(disk_hash, hash_hex(v1));
                assert_eq!(disk_content.as_deref(), Some("version 1\n"));
            }
            other => panic!("expected Conflict for None hash, got {other:?}"),
        }
        assert_eq!(fs::read(&file).unwrap(), v1);

        // External write v2 arrives before first save.
        fs::write(&file, v2).unwrap();
        let v2_hash = match atomic_write_if_hash_matches(
            &file,
            Some(dir.path()),
            mine,
            Some(&src.hash),
            false,
            |_| panic!("temp file must not be created on conflict"),
        )
        .unwrap()
        {
            SaveOutcome::Conflict {
                disk_hash,
                disk_content,
            } => {
                assert_eq!(disk_hash, hash_hex(v2));
                assert_eq!(disk_content.as_deref(), Some("version 2\n"));
                disk_hash
            }
            other => panic!("expected Conflict against v2, got {other:?}"),
        };
        assert_eq!(fs::read(&file).unwrap(), v2);

        // External write v3 lands before the user confirms "Keep mine" against v2.
        fs::write(&file, v3).unwrap();
        let v3_hash = match atomic_write_if_hash_matches(
            &file,
            Some(dir.path()),
            mine,
            Some(&v2_hash),
            false,
            |_| panic!("temp file must not be created on stale conflict retry"),
        )
        .unwrap()
        {
            SaveOutcome::Conflict {
                disk_hash,
                disk_content,
            } => {
                assert_eq!(disk_hash, hash_hex(v3));
                assert_eq!(disk_content.as_deref(), Some("version 3\n"));
                disk_hash
            }
            other => panic!("expected Conflict against v3, got {other:?}"),
        };
        assert_eq!(fs::read(&file).unwrap(), v3);

        // Retry with v3's hash succeeds and hands back v3 as previous_bytes for backup.
        match atomic_write_if_hash_matches(
            &file,
            Some(dir.path()),
            mine,
            Some(&v3_hash),
            false,
            |_| {},
        )
        .unwrap()
        {
            SaveOutcome::Saved {
                new_hash,
                byte_len,
                saved_bytes,
                previous_bytes,
            } => {
                assert_eq!(new_hash, hash_hex(mine));
                assert_eq!(byte_len, mine.len() as u64);
                assert_eq!(saved_bytes, mine);
                assert_eq!(previous_bytes.as_deref(), Some(v3.as_slice()));
            }
            other => panic!("expected Saved against v3, got {other:?}"),
        }
        assert_eq!(fs::read(&file).unwrap(), mine);
        assert_eq!(count_temp_files(dir.path()), 0);
    }

    #[cfg(unix)]
    #[test]
    fn failed_write_in_read_only_dir_preserves_original_and_leaves_no_temp_files() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let sub = dir.path().join("locked");
        fs::create_dir(&sub).unwrap();
        let file = sub.join("doc.md");
        let original = b"# Original\n";
        fs::write(&file, original).unwrap();
        let src = load_editable_source(&file, Some(dir.path())).unwrap();

        fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
        let res = atomic_write_if_hash_matches(
            &file,
            Some(dir.path()),
            b"# Modified\n",
            Some(&src.hash),
            false,
            |_| {},
        );
        // Restore write permission immediately so cleanup and assertions always succeed.
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();

        assert!(res.is_err(), "write in read-only dir must fail");
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(count_temp_files(&sub), 0);
    }

    #[test]
    fn rejects_symlink_pointing_outside_root() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            let root = TempDir::new().unwrap();
            let outside = TempDir::new().unwrap();
            let outside_file = outside.path().join("secret.md");
            let secret = b"do not touch\n";
            fs::write(&outside_file, secret).unwrap();

            let link = root.path().join("escape.md");
            symlink(&outside_file, &link).unwrap();

            assert!(matches!(
                load_editable_source(&link, Some(root.path())),
                Err(CoreError::PathOutsideRoot)
            ));
            let res = atomic_write_if_hash_matches(
                &link,
                Some(root.path()),
                b"overwrite\n",
                Some(&hash_hex(secret)),
                false,
                |_| panic!("must never create temp file for symlink"),
            );
            assert!(matches!(res, Err(CoreError::PathOutsideRoot)));
            assert_eq!(fs::read(&outside_file).unwrap(), secret);
        }
    }

    #[test]
    fn marks_invalid_utf8_oversize_mixed_and_bare_cr_as_read_only() {
        let dir = TempDir::new().unwrap();

        let bad_utf8 = dir.path().join("bad.md");
        fs::write(&bad_utf8, [0x23, 0x20, 0xff, 0xfe, b'\n']).unwrap();
        let src = load_editable_source(&bad_utf8, Some(dir.path())).unwrap();
        assert!(src.read_only);
        assert_eq!(
            src.read_only_reason.as_deref(),
            Some("File is not valid UTF-8 (read-only).")
        );
        assert!(!src.content.is_empty());

        let huge = dir.path().join("huge.md");
        let huge_bytes = vec![b'a'; MAX_RENDER_BYTES + 1];
        fs::write(&huge, &huge_bytes).unwrap();
        let src = load_editable_source(&huge, Some(dir.path())).unwrap();
        assert!(src.read_only);
        assert_eq!(
            src.read_only_reason.as_deref(),
            Some("File is over 2 MB (read-only).")
        );
        assert!(src.content.is_empty());
        assert!(src.hash.is_empty());

        let mixed = dir.path().join("mixed.md");
        fs::write(&mixed, b"one\r\ntwo\nthree\n").unwrap();
        let src = load_editable_source(&mixed, Some(dir.path())).unwrap();
        assert!(src.read_only);
        assert_eq!(
            src.read_only_reason.as_deref(),
            Some("File has mixed line endings (read-only).")
        );
        assert_eq!(src.content, "one\ntwo\nthree\n");

        let bare_cr = dir.path().join("bare_cr.md");
        fs::write(&bare_cr, b"one\rtwo\rthree").unwrap();
        let src = load_editable_source(&bare_cr, Some(dir.path())).unwrap();
        assert!(src.read_only);
        assert_eq!(
            src.read_only_reason.as_deref(),
            Some("File has mixed line endings (read-only).")
        );
        assert_eq!(src.content, "one\ntwo\nthree");
    }

    #[test]
    fn allow_create_controls_missing_file_and_root_containment() {
        let root = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let missing_inside = root.path().join("recreated.md");
        let missing_outside = outside.path().join("outside.md");
        let data = b"# Recreated\n";

        let err = atomic_write_if_hash_matches(
            &missing_inside,
            Some(root.path()),
            data,
            None,
            false,
            |_| {},
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::Io(_)));
        assert!(!missing_inside.exists());

        let outside_err = atomic_write_if_hash_matches(
            &missing_outside,
            Some(root.path()),
            data,
            None,
            true,
            |_| {},
        )
        .unwrap_err();
        assert!(matches!(outside_err, CoreError::PathOutsideRoot));
        assert!(!missing_outside.exists());

        match atomic_write_if_hash_matches(
            &missing_inside,
            Some(root.path()),
            data,
            None,
            true,
            |_| {},
        )
        .unwrap()
        {
            SaveOutcome::Saved {
                new_hash,
                byte_len,
                saved_bytes,
                previous_bytes,
            } => {
                assert_eq!(new_hash, hash_hex(data));
                assert_eq!(byte_len, data.len() as u64);
                assert_eq!(saved_bytes, data);
                assert!(previous_bytes.is_none());
            }
            other => panic!("expected Saved when recreating inside root, got {other:?}"),
        }
        assert_eq!(fs::read(&missing_inside).unwrap(), data);
        assert_eq!(count_temp_files(root.path()), 0);
    }
}
