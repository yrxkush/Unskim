use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("file not found in session registry (id {0}); reopen the file")]
    UnknownFileId(u64),

    #[error("image not found for this document (id {0}); reload the file")]
    UnknownImageId(usize),

    #[error("unsupported file type; choose a .md, .markdown, or .mdx file")]
    UnsupportedFileType,

    #[error("image path is invalid: {0}")]
    InvalidImagePath(&'static str),

    #[error("image path points outside the allowed folder")]
    PathOutsideRoot,

    #[error("unsupported image format; only PNG, JPEG, GIF, and WebP are allowed")]
    UnsupportedImageFormat,

    #[error("image file content does not match its extension")]
    ImageContentMismatch,

    #[error("image exceeds the 5 MB display limit")]
    ImageTooLarge,

    #[error("target is not a regular file")]
    NotAFile,

    #[error("link blocked: {0}")]
    BlockedUrl(&'static str),

    #[error("failed to watch folder: {0}")]
    Watch(String),

    #[error("file is read-only: {0}")]
    ReadOnly(&'static str),

    #[error("history error: {0}")]
    History(String),

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("failed to read file: {0}")]
    Io(#[from] std::io::Error),
}
