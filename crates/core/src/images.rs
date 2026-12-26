use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;

use crate::CoreError;
use crate::registry::open_contained_regular_file;

/// Maximum local image size allowed for inline `data:` URI loading (5 MB).
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageMime {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageMime {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageMime::Png => "image/png",
            ImageMime::Jpeg => "image/jpeg",
            ImageMime::Gif => "image/gif",
            ImageMime::Webp => "image/webp",
        }
    }
}

/// Validates a relative image path string from Markdown without touching the filesystem.
/// Rejects absolute paths, path traversal (`..`), NUL/control characters, backslashes,
/// query/fragment tricks, and non-raster extensions (including SVG).
pub fn validate_relative_image_path(raw: &str) -> Result<(PathBuf, ImageMime), CoreError> {
    if raw.is_empty() {
        return Err(CoreError::InvalidImagePath("empty path"));
    }
    if raw.chars().any(char::is_control) {
        return Err(CoreError::InvalidImagePath("control character in path"));
    }
    if raw.contains('\\') {
        return Err(CoreError::InvalidImagePath("backslash in path"));
    }
    if raw.contains('?') || raw.contains('#') {
        return Err(CoreError::InvalidImagePath(
            "query or fragment not allowed in image path",
        ));
    }

    let path = Path::new(raw);
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir => return Err(CoreError::PathOutsideRoot),
            Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::InvalidImagePath("absolute path not allowed"));
            }
        }
    }

    if normalized.as_os_str().is_empty() {
        return Err(CoreError::InvalidImagePath("empty path"));
    }

    let mime = mime_from_extension(&normalized)?;
    Ok((normalized, mime))
}

/// Loads a local raster image strictly from inside `allowed_root`, resolving relative to `base_dir`.
/// Canonicalizes paths after joining so symlinks pointing outside `allowed_root` are rejected.
pub fn load_local_image_data_uri(
    allowed_root: &Path,
    base_dir: &Path,
    rel_path: &str,
) -> Result<String, CoreError> {
    let (clean_rel, expected_mime) = validate_relative_image_path(rel_path)?;

    let canonical_root = fs::canonicalize(allowed_root)?;
    let canonical_base = fs::canonicalize(base_dir)?;
    if !canonical_base.starts_with(&canonical_root) {
        return Err(CoreError::PathOutsideRoot);
    }

    let candidate = canonical_base.join(clean_rel);
    let (_canonical_candidate, file, metadata) =
        open_contained_regular_file(&candidate, Some(&canonical_root), false)?;
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(CoreError::ImageTooLarge);
    }

    let mut buf = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut buf)?;
    if (buf.len() as u64) > MAX_IMAGE_BYTES {
        return Err(CoreError::ImageTooLarge);
    }

    let sniffed = sniff_mime(&buf).ok_or(CoreError::UnsupportedImageFormat)?;
    if sniffed != expected_mime {
        return Err(CoreError::ImageContentMismatch);
    }

    let encoded = BASE64_STANDARD.encode(&buf);
    Ok(format!("data:{};base64,{encoded}", sniffed.as_str()))
}

fn mime_from_extension(path: &Path) -> Result<ImageMime, CoreError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => Ok(ImageMime::Png),
        Some("jpg" | "jpeg") => Ok(ImageMime::Jpeg),
        Some("gif") => Ok(ImageMime::Gif),
        Some("webp") => Ok(ImageMime::Webp),
        _ => Err(CoreError::UnsupportedImageFormat),
    }
}

fn sniff_mime(bytes: &[u8]) -> Option<ImageMime> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageMime::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageMime::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageMime::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageMime::Webp)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    const TINY_PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R',
    ];

    #[test]
    fn loads_valid_png_inside_root() {
        let dir = TempDir::new().unwrap();
        let img_dir = dir.path().join("images");
        fs::create_dir(&img_dir).unwrap();
        fs::write(img_dir.join("ok.png"), TINY_PNG).unwrap();

        let uri = load_local_image_data_uri(dir.path(), dir.path(), "./images/ok.png").unwrap();
        assert!(uri.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn rejects_parent_traversal() {
        let dir = TempDir::new().unwrap();
        let err =
            load_local_image_data_uri(dir.path(), dir.path(), "../../etc/passwd").unwrap_err();
        assert!(matches!(err, CoreError::PathOutsideRoot));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape() {
        let project = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let secret_png = outside.path().join("secret.png");
        fs::write(&secret_png, TINY_PNG).unwrap();

        let link = project.path().join("escape.png");
        symlink(&secret_png, &link).unwrap();

        let err =
            load_local_image_data_uri(project.path(), project.path(), "escape.png").unwrap_err();
        assert!(matches!(err, CoreError::PathOutsideRoot));
    }

    #[test]
    fn rejects_svg_and_disguised_html() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("vec.svg"), b"<svg onload=alert(1)></svg>").unwrap();
        assert!(matches!(
            load_local_image_data_uri(dir.path(), dir.path(), "vec.svg").unwrap_err(),
            CoreError::UnsupportedImageFormat
        ));

        fs::write(dir.path().join("fake.png"), b"<script>alert(1)</script>").unwrap();
        assert!(matches!(
            load_local_image_data_uri(dir.path(), dir.path(), "fake.png").unwrap_err(),
            CoreError::UnsupportedImageFormat
        ));
    }

    #[test]
    fn rejects_oversized_image() {
        let dir = TempDir::new().unwrap();
        let mut big = TINY_PNG.to_vec();
        big.resize((MAX_IMAGE_BYTES as usize) + 1, 0);
        fs::write(dir.path().join("big.png"), big).unwrap();

        assert!(matches!(
            load_local_image_data_uri(dir.path(), dir.path(), "big.png").unwrap_err(),
            CoreError::ImageTooLarge
        ));
    }
}
