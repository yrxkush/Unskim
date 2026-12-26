pub mod error;
pub mod images;
pub mod links;
pub mod registry;
pub mod render;
pub mod watcher;

pub use error::CoreError;
pub use registry::{FileId, FileRegistry, LocalImageTarget, ReloadResult, is_markdown_path};
pub use render::{
    Heading, LocalImageRef, MAX_PLAIN_TEXT_BYTES, MAX_RENDER_BYTES, RenderMode, RenderedDocument,
    RenderedMarkdown, render_document_bytes, render_markdown, sanitize_html,
};
pub use watcher::{DEFAULT_DEBOUNCE, SingleFileWatcher};
