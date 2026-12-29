pub mod comments;
pub mod db;
pub mod diff;
pub mod error;
pub mod history;
pub mod images;
pub mod indexer;
pub mod ipc_proto;
pub mod links;
pub mod provenance;
pub mod reality;
pub mod registry;
pub mod render;
pub mod section_diff;
pub mod stack;
pub mod triage;
pub mod watcher;
pub mod writer;

pub use comments::{
    CommentRow, CommentStatus, QuoteAnchor, find_quote_anchor, format_comments_for_agent,
};
pub use db::{
    ALLOWED_EDITORS, AppSettings, DEFAULT_FONT_SIZE, DEFAULT_SIDEBAR_WIDTH, Database, FileRow,
    FileStatus, IndexedFileTarget, MAX_FONT_SIZE, MAX_SIDEBAR_WIDTH, MIN_FONT_SIZE,
    MIN_SIDEBAR_WIDTH, ProjectRecord, ProjectSummary, ScanStats, SearchHit,
};
pub use diff::{
    DiffLine, DiffLineKind, DocumentDiff, HunkPatch, apply_hunk_revert, compute_diff, diff_stats,
};
pub use error::CoreError;
pub use indexer::{
    FolderSkipReason, IGNORED_DIRS, check_folder_conflict, collect_scan_entries,
    contains_markdown_file, discover_child_projects, folder_display_name, hash_file_streaming,
    is_ignored_dir_name, path_has_ignored_dir, scan_project, scan_single_file,
};
pub use links::{ExternalUrlInfo, validate_external_url, validate_external_url_info};
pub use provenance::{
    ProvenanceInput, ProvenanceRecord, ProvenanceSource, ProvenanceSummary,
    infer_provenance_for_file, parse_frontmatter_provenance, read_git_head_branch,
    read_sidecar_provenance, summarize_provenance,
};
pub use reality::{
    RealityContext, RealityFinding, RealityReport, RealitySeverity, SymbolIndex,
    check_document_reality, compute_repo_stamp,
};
pub use registry::{
    FileId, FileRegistry, LocalImageTarget, OpenWithBytesResult, ReloadResult, is_markdown_path,
    is_symlink_or_reparse_point, is_windows_reserved_device_name, open_contained_regular_file,
    open_regular_file_nofollow, read_file_bytes_contained, strip_windows_verbatim_prefix,
};
pub use render::{
    Heading, LocalImageRef, MAX_PLAIN_TEXT_BYTES, MAX_RENDER_BYTES, RenderMode, RenderedDocument,
    RenderedMarkdown, render_document_bytes, render_markdown, sanitize_html,
    toggle_markdown_task_checkbox,
};
pub use section_diff::{
    SectionChangeKind, SectionDiffItem, SectionDiffReport, compute_section_diff,
    compute_section_line_diff,
};
pub use stack::{compute_directory_stacks, compute_stack_key, compute_stack_rank};
pub use triage::{ReviewState, TriageLevel, TriageResult, classify_document, normalize_tag};
pub use watcher::{
    DEFAULT_DEBOUNCE, EDITOR_TEMP_PREFIX, ProjectFsEvent, ProjectWatcher, SingleFileWatcher,
    is_editor_temp_path,
};

/// Returns the lowercase BLAKE3 hex digest for `bytes`.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
