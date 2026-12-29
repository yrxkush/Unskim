use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::indexer::{is_ignored_dir_name, path_has_ignored_dir};
use crate::registry::open_regular_file_nofollow;
use crate::render::MAX_RENDER_BYTES;

pub const MAX_FINDINGS: usize = 250;
pub const MAX_INDEXED_FILES: usize = 15_000;
pub const MAX_PATH_INDEX_FILES: usize = 30_000;
pub const MAX_SYMBOL_FILE_BYTES: u64 = 512 * 1024;
pub const MAX_LINE_COUNT_BYTES: u64 = 4 * 1024 * 1024;

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_LOCKFILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_WORKSPACE_MEMBERS: usize = 64;
const MAX_SYMLINK_HOPS: usize = 40;
const LINE_COUNT_CHUNK_BYTES: usize = 16 * 1024;

const MANIFEST_FILES: &[&str] = &[
    "package.json",
    "Cargo.toml",
    "Cargo.lock",
    "Makefile",
    "makefile",
];

const BARE_PATH_EXTENSIONS: &[&str] = &[
    "rs", "ts", "js", "svelte", "py", "go", "md", "json", "toml", "yml", "yaml", "sh", "css",
    "html",
];

const CODE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "svelte", "py", "go", "swift", "c", "h", "cpp",
    "hpp", "java", "kt", "rb", "zig",
];

const SHELL_FENCE_LANGS: &[&str] = &["bash", "sh", "zsh", "shell"];

const MIME_PREFIXES: &[&str] = &[
    "text/",
    "application/",
    "image/",
    "audio/",
    "video/",
    "font/",
    "multipart/",
    "model/",
];

const URI_SCHEME_PREFIXES: &[&str] = &[
    "http:",
    "https:",
    "mailto:",
    "data:",
    "javascript:",
    "vbscript:",
    "ftp:",
    "tel:",
    "blob:",
    "about:",
    "file:",
    "ws:",
    "wss:",
];

const YARN_BUILTINS: &[&str] = &[
    "access",
    "add",
    "audit",
    "autoclean",
    "bin",
    "cache",
    "check",
    "config",
    "constraints",
    "create",
    "dedupe",
    "dlx",
    "exec",
    "explain",
    "global",
    "help",
    "import",
    "info",
    "init",
    "install",
    "licenses",
    "link",
    "list",
    "login",
    "logout",
    "node",
    "outdated",
    "owner",
    "pack",
    "patch",
    "plugin",
    "policies",
    "publish",
    "rebuild",
    "remove",
    "run",
    "self-update",
    "set",
    "stage",
    "tag",
    "team",
    "unlink",
    "unplug",
    "up",
    "upgrade",
    "version",
    "versions",
    "why",
    "workspace",
    "workspaces",
];

const DECL_KEYWORDS: &[&str] = &[
    "fn",
    "struct",
    "enum",
    "trait",
    "type",
    "const",
    "function",
    "class",
    "interface",
    "def",
    "func",
];

const IGNORED_DECL_NAMES: &[&str] = &[
    "self",
    "Self",
    "super",
    "crate",
    "let",
    "mut",
    "ref",
    "where",
    "in",
    "true",
    "false",
    "null",
    "none",
    "undefined",
];

const IGNORED_QUALIFIED_PREFIXES: &[&str] =
    &["std", "core", "alloc", "tokio", "serde", "serde_json"];

const IGNORED_SYMBOLS: &[&str] = &[
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "PathBuf",
    "OsStr",
    "OsString",
    "IoError",
    "RwLock",
    "RefCell",
    "PhantomData",
    "IntoIterator",
    "PartialEq",
    "PartialOrd",
    "TryFrom",
    "TryInto",
    "AsRef",
    "AsMut",
    "DerefMut",
    "Serialize",
    "Deserialize",
    "TypeScript",
    "JavaScript",
    "GitHub",
    "GitLab",
    "MacOS",
    "DevTools",
    "WebView",
    "OpenAI",
    "SQLite",
    "PostgreSQL",
    "GraphQL",
    "TypeError",
    "RangeError",
    "SyntaxError",
    "Float32Array",
    "Uint8Array",
    "ArrayBuffer",
    "DataView",
    "WeakMap",
    "WeakSet",
    "AbortController",
    "EventTarget",
    "FormData",
    "URLSearchParams",
    "DateTime",
    "LocalStorage",
    "SessionStorage",
    "HTMLElement",
    "HTMLInputElement",
    "MouseEvent",
    "KeyboardEvent",
    "select",
    "insert",
    "update",
    "delete",
    "where",
    "order",
    "group",
    "table",
    "index",
    "values",
    "create",
    "alter",
    "drop",
    "count",
    "distinct",
    "having",
    "exists",
    "union",
    "inner",
    "outer",
    "between",
    "coalesce",
    "concat",
    "substring",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RealitySeverity {
    MissingPath,
    UnresolvedName,
    AmbiguousPath,
    LineOutOfRange,
    OutOfRoot,
    UnknownScript,
    UnknownSymbol,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RealityFinding {
    pub severity: RealitySeverity,
    pub token: String,
    pub line: usize,
    pub message: String,
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RealityReport {
    pub content_hash: String,
    pub repo_stamp: String,
    pub findings: Vec<RealityFinding>,
    pub missing_paths: usize,
    #[serde(default)]
    pub unresolved_names: usize,
    #[serde(default)]
    pub ambiguous_paths: usize,
    pub line_errors: usize,
    pub unknown_scripts: usize,
    pub unknown_symbols: usize,
    pub symbols_skipped: Option<String>,
    pub checked_at: i64,
}

#[derive(Debug, Default)]
pub struct SymbolIndex {
    symbols_by_file: HashMap<PathBuf, Vec<String>>,
    refcounts: HashMap<String, usize>,
    skipped_reason: Option<String>,
}

impl SymbolIndex {
    pub fn build(root: &Path) -> Self {
        let Ok(canonical_root) = fs::canonicalize(root) else {
            return Self::default();
        };

        let mut index = Self::default();
        let root_for_filter = canonical_root.clone();
        let walker = WalkBuilder::new(&canonical_root)
            .hidden(false)
            .git_ignore(true)
            .git_global(false)
            .git_exclude(false)
            .follow_links(false)
            .filter_entry(move |entry| {
                if entry.path() == root_for_filter {
                    return true;
                }
                if entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                    return !is_ignored_dir_name(entry.file_name());
                }
                true
            })
            .build();

        let mut indexed_files = 0usize;
        for result in walker {
            let Ok(entry) = result else {
                continue;
            };
            if !entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
                continue;
            }
            let path = entry.path();
            if path_has_ignored_dir(&canonical_root, path) || !is_code_extension(path) {
                continue;
            }
            if indexed_files >= MAX_INDEXED_FILES {
                index.skipped_reason = Some("repo_too_large".to_string());
                break;
            }
            let Ok(canonical_file) = fs::canonicalize(path) else {
                continue;
            };
            if !canonical_file.starts_with(&canonical_root)
                || path_has_ignored_dir(&canonical_root, &canonical_file)
            {
                continue;
            }
            if let Some(symbols) = read_and_extract_symbols(&canonical_file) {
                indexed_files += 1;
                index.insert_symbols(canonical_file, symbols);
            }
        }

        index
    }

    pub fn update_file(&mut self, root: &Path, path: &Path) {
        let Ok(canonical_root) = fs::canonicalize(root) else {
            return;
        };
        let Ok(canonical_file) = fs::canonicalize(path) else {
            self.remove_file(path);
            return;
        };
        if !canonical_file.starts_with(&canonical_root)
            || path_has_ignored_dir(&canonical_root, &canonical_file)
            || !is_code_extension(&canonical_file)
        {
            self.remove_file(&canonical_file);
            return;
        }

        let already_indexed = self.symbols_by_file.contains_key(&canonical_file);
        self.remove_file_inner(&canonical_file);
        if !already_indexed && self.symbols_by_file.len() >= MAX_INDEXED_FILES {
            self.skipped_reason = Some("repo_too_large".to_string());
            return;
        }
        if let Some(symbols) = read_and_extract_symbols(&canonical_file) {
            self.insert_symbols(canonical_file, symbols);
        }
    }

    pub fn remove_file(&mut self, path: &Path) {
        if self.remove_file_inner(path) {
            return;
        }
        if let Some(canonical_guess) = canonicalize_possibly_deleted(path) {
            self.remove_file_inner(&canonical_guess);
        }
    }

    pub fn contains(&self, symbol: &str) -> bool {
        self.refcounts.contains_key(symbol)
    }

    pub fn symbol_count(&self) -> usize {
        self.refcounts.len()
    }

    pub fn skipped_reason(&self) -> Option<&str> {
        self.skipped_reason.as_deref()
    }

    fn insert_symbols(&mut self, canonical_file: PathBuf, symbols: Vec<String>) {
        for sym in &symbols {
            *self.refcounts.entry(sym.clone()).or_insert(0) += 1;
        }
        self.symbols_by_file.insert(canonical_file, symbols);
    }

    fn remove_file_inner(&mut self, path: &Path) -> bool {
        let Some(old_symbols) = self.symbols_by_file.remove(path) else {
            return false;
        };
        for sym in old_symbols {
            if let Some(count) = self.refcounts.get_mut(&sym) {
                if *count <= 1 {
                    self.refcounts.remove(&sym);
                } else {
                    *count -= 1;
                }
            }
        }
        true
    }
}

pub fn compute_repo_stamp(root: &Path) -> String {
    let mut hasher = blake3::Hasher::new();
    let Ok(canonical_root) = fs::canonicalize(root) else {
        hasher.update(b"missing-root\0");
        hasher.update(root.to_string_lossy().as_bytes());
        return hasher.finalize().to_hex().to_string();
    };

    hasher.update(canonical_root.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    if let Ok(meta) = fs::symlink_metadata(&canonical_root) {
        hash_timestamp(&mut hasher, meta.modified().ok());
    } else {
        hasher.update(b"nometa");
    }

    for name in MANIFEST_FILES {
        hasher.update(b"\0");
        hasher.update(name.as_bytes());
        hasher.update(b"=");
        let candidate = canonical_root.join(name);
        match fs::symlink_metadata(&candidate) {
            Ok(meta) => {
                let tag = if meta.file_type().is_symlink() {
                    b"S"
                } else if meta.file_type().is_file() {
                    b"F"
                } else {
                    b"O"
                };
                hasher.update(tag);
                hasher.update(&meta.len().to_le_bytes());
                hash_timestamp(&mut hasher, meta.modified().ok());
            }
            Err(_) => {
                hasher.update(b"-");
            }
        }
    }

    hasher.finalize().to_hex().to_string()
}

/// Reusable repository-level context for Reality Check passes.
///
/// Builds manifest tables, canonical root, repo stamp, file index, and line-count cache
/// once and shares them across every document checked via [`RealityContext::check`].
pub struct RealityContext<'a> {
    canonical_root: Option<PathBuf>,
    raw_root: PathBuf,
    repo_stamp: String,
    manifests: Manifests,
    active_symbols: Option<&'a SymbolIndex>,
    symbols_skipped: Option<String>,
    file_index: Option<ProjectFileIndex>,
    line_count_cache: HashMap<PathBuf, Option<usize>>,
}

impl<'a> RealityContext<'a> {
    pub fn new(root: &Path, symbol_index: Option<&'a SymbolIndex>) -> Self {
        let repo_stamp = compute_repo_stamp(root);
        let symbols_skipped = symbol_index.and_then(|idx| idx.skipped_reason().map(str::to_string));
        let active_symbols =
            symbol_index.filter(|idx| idx.skipped_reason().is_none() && idx.symbol_count() > 0);
        let canonical_root = fs::canonicalize(root).ok();
        let manifests = canonical_root
            .as_deref()
            .map(|canon| load_manifests(canon, root))
            .unwrap_or_default();

        Self {
            canonical_root,
            raw_root: root.to_path_buf(),
            repo_stamp,
            manifests,
            active_symbols,
            symbols_skipped,
            file_index: None,
            line_count_cache: HashMap::new(),
        }
    }

    pub fn repo_stamp(&self) -> &str {
        &self.repo_stamp
    }

    pub fn check(
        &mut self,
        doc_rel_path: &str,
        markdown: &str,
        content_hash: &str,
    ) -> RealityReport {
        let checked_at = current_unix_secs();

        if markdown.len() > MAX_RENDER_BYTES {
            return RealityReport {
                content_hash: content_hash.to_string(),
                repo_stamp: self.repo_stamp.clone(),
                findings: Vec::new(),
                missing_paths: 0,
                unresolved_names: 0,
                ambiguous_paths: 0,
                line_errors: 0,
                unknown_scripts: 0,
                unknown_symbols: 0,
                symbols_skipped: Some("file_too_large".to_string()),
                checked_at,
            };
        }

        let Some(canonical_root) = self.canonical_root.clone() else {
            return RealityReport {
                content_hash: content_hash.to_string(),
                repo_stamp: self.repo_stamp.clone(),
                findings: Vec::new(),
                missing_paths: 0,
                unresolved_names: 0,
                ambiguous_paths: 0,
                line_errors: 0,
                unknown_scripts: 0,
                unknown_symbols: 0,
                symbols_skipped: self.symbols_skipped.clone(),
                checked_at,
            };
        };

        let doc_base_rel = resolve_doc_parent_rel(&canonical_root, &self.raw_root, doc_rel_path);

        let mut options = Options::default();
        options.extension.strikethrough = true;
        options.extension.table = true;
        options.extension.autolink = true;
        options.extension.tasklist = true;
        options.extension.footnotes = true;
        options.extension.alerts = true;
        options.extension.front_matter_delimiter = Some("---".to_string());
        options.render.r#unsafe = false;

        let arena = Arena::new();
        let ast_root = parse_document(&arena, markdown, &options);

        let report = RealityReport {
            content_hash: content_hash.to_string(),
            repo_stamp: self.repo_stamp.clone(),
            findings: Vec::new(),
            missing_paths: 0,
            unresolved_names: 0,
            ambiguous_paths: 0,
            line_errors: 0,
            unknown_scripts: 0,
            unknown_symbols: 0,
            symbols_skipped: self.symbols_skipped.clone(),
            checked_at,
        };

        let mut checker = DocumentChecker {
            ctx: self,
            canonical_root,
            doc_base_rel,
            seen_findings: HashSet::new(),
            report,
        };

        checker.walk(ast_root);
        checker.report
    }
}

pub fn check_document_reality(
    root: &Path,
    doc_rel_path: &str,
    markdown: &str,
    content_hash: &str,
    symbol_index: Option<&SymbolIndex>,
) -> RealityReport {
    RealityContext::new(root, symbol_index).check(doc_rel_path, markdown, content_hash)
}

struct DocumentChecker<'a, 'b> {
    ctx: &'b mut RealityContext<'a>,
    canonical_root: PathBuf,
    doc_base_rel: Vec<OsString>,
    seen_findings: HashSet<(RealitySeverity, String)>,
    report: RealityReport,
}

impl<'a, 'b> DocumentChecker<'a, 'b> {
    fn is_capped(&self) -> bool {
        self.report.findings.len() >= MAX_FINDINGS
    }

    fn push_finding(
        &mut self,
        severity: RealitySeverity,
        token: String,
        line: usize,
        message: String,
        suggestion: Option<String>,
    ) {
        if self.is_capped() {
            return;
        }
        if !self.seen_findings.insert((severity, token.clone())) {
            return;
        }
        match severity {
            RealitySeverity::MissingPath | RealitySeverity::OutOfRoot => {
                self.report.missing_paths += 1;
            }
            RealitySeverity::UnresolvedName => {
                self.report.unresolved_names += 1;
            }
            RealitySeverity::AmbiguousPath => {
                self.report.ambiguous_paths += 1;
            }
            RealitySeverity::LineOutOfRange => {
                self.report.line_errors += 1;
            }
            RealitySeverity::UnknownScript => {
                self.report.unknown_scripts += 1;
            }
            RealitySeverity::UnknownSymbol => {
                self.report.unknown_symbols += 1;
            }
        }
        self.report.findings.push(RealityFinding {
            severity,
            token,
            line: line.max(1),
            message,
            suggestion,
        });
    }

    fn walk<'c>(&mut self, node: &'c AstNode<'c>) {
        if self.is_capped() {
            return;
        }

        let line = node_source_line(node);
        let value = node.data.borrow().value.clone();
        match value {
            NodeValue::Link(link) => {
                self.check_markdown_link(&link.url, line);
            }
            NodeValue::Image(image) => {
                self.check_markdown_link(&image.url, line);
            }
            NodeValue::Code(code) => {
                self.check_inline_code(&code.literal, line);
            }
            NodeValue::CodeBlock(block) => {
                if block.fenced {
                    let lang = block
                        .info
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if SHELL_FENCE_LANGS.contains(&lang.as_str()) {
                        let start_line = line + 1;
                        for (offset, raw_line) in block.literal.lines().enumerate() {
                            if self.is_capped() {
                                return;
                            }
                            self.check_shell_line(raw_line, start_line + offset);
                        }
                    }
                }
                return;
            }
            _ => {}
        }

        for child in node.children() {
            if self.is_capped() {
                return;
            }
            self.walk(child);
        }
    }

    fn check_markdown_link(&mut self, raw_url: &str, line: usize) {
        let trimmed = raw_url.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with('/')
            || contains_shell_substitution(trimmed)
            || is_external_or_non_file_url(trimmed)
        {
            return;
        }

        let (before_fragment, fragment) = match trimmed.split_once('#') {
            Some((path_part, frag)) => (path_part, Some(frag)),
            None => (trimmed, None),
        };
        let (path_no_query, _query) = match before_fragment.split_once('?') {
            Some((path_part, query)) => (path_part, Some(query)),
            None => (before_fragment, None),
        };
        if path_no_query.is_empty() {
            return;
        }

        let Some(decoded_path) = percent_decode_utf8(path_no_query) else {
            return;
        };
        if should_ignore_path_value(&decoded_path) {
            return;
        }

        let line_cite = fragment.and_then(parse_line_fragment);
        let token = trimmed.to_string();
        let exact = resolve_contained_path(
            &self.canonical_root,
            &self.ctx.raw_root,
            &self.doc_base_rel,
            Path::new(&decoded_path),
        );
        let resolved = self.fallback_by_name_or_suffix(exact, &decoded_path);
        // Markdown links and images are explicit references and always count as missing if absent.
        self.handle_path_resolution(&token, &resolved, line_cite, line, true);
    }

    fn check_inline_code(&mut self, literal: &str, line: usize) {
        let trimmed = literal.trim();
        if trimmed.is_empty() || contains_shell_substitution(trimmed) {
            return;
        }

        if trimmed.contains(char::is_whitespace) {
            self.check_shell_line(trimmed, line);
            return;
        }

        if let Some((path_part, line_cite)) = parse_backtick_path_token(trimmed) {
            // Bare package names matching a manifest dependency (e.g. `highlight.js`) are not files.
            if !path_part.contains('/') && self.ctx.manifests.is_ignored_dep(path_part) {
                return;
            }
            let root_resolved = resolve_contained_path(
                &self.canonical_root,
                &self.ctx.raw_root,
                &[],
                Path::new(path_part),
            );
            let exact = match root_resolved {
                ResolvedPath::Exists { .. } | ResolvedPath::OutOfRoot => root_resolved,
                ResolvedPath::Missing if !self.doc_base_rel.is_empty() => resolve_contained_path(
                    &self.canonical_root,
                    &self.ctx.raw_root,
                    &self.doc_base_rel,
                    Path::new(path_part),
                ),
                ResolvedPath::Missing => ResolvedPath::Missing,
                ResolvedPath::Ambiguous { .. } => root_resolved,
            };
            let final_resolved = self.fallback_by_name_or_suffix(exact, path_part);
            // Slash-containing repo paths and explicit line citations are high-confidence;
            // bare inline filenames (e.g. `plan-final.md`, `CLAUDE.md`) are quiet informational notes.
            let is_explicit_ref = path_part.contains('/') || line_cite.is_some();
            self.handle_path_resolution(trimmed, &final_resolved, line_cite, line, is_explicit_ref);
            return;
        }

        if let Some(idx) = self.ctx.active_symbols {
            self.check_symbol_token(trimmed, idx, line);
        }
    }

    fn fallback_by_name_or_suffix(&mut self, exact: ResolvedPath, raw_path: &str) -> ResolvedPath {
        if !matches!(exact, ResolvedPath::Missing) || !can_match_by_name_or_suffix(raw_path) {
            return exact;
        }
        let canon_root = &self.canonical_root;
        let idx = self
            .ctx
            .file_index
            .get_or_insert_with(|| ProjectFileIndex::build(canon_root));
        let (matches, is_dir) = idx.find_matches(raw_path);
        match matches.len() {
            0 => ResolvedPath::Missing,
            1 => ResolvedPath::Exists {
                path: self.canonical_root.join(&matches[0]),
                is_file: !is_dir,
            },
            _ => ResolvedPath::Ambiguous {
                matches: matches.iter().map(|p| format_rel_display(p)).collect(),
                is_dir,
            },
        }
    }

    fn handle_path_resolution(
        &mut self,
        token: &str,
        resolved: &ResolvedPath,
        line_cite: Option<(usize, Option<usize>)>,
        doc_line: usize,
        is_explicit_ref: bool,
    ) {
        match resolved {
            ResolvedPath::OutOfRoot => {
                self.push_finding(
                    RealitySeverity::OutOfRoot,
                    token.to_string(),
                    doc_line,
                    format!("Path `{token}` resolves outside the project root."),
                    None,
                );
            }
            ResolvedPath::Missing => {
                if is_explicit_ref {
                    self.push_finding(
                        RealitySeverity::MissingPath,
                        token.to_string(),
                        doc_line,
                        format!("Referenced path `{token}` does not exist."),
                        None,
                    );
                } else {
                    self.push_finding(
                        RealitySeverity::UnresolvedName,
                        token.to_string(),
                        doc_line,
                        format!("Bare filename `{token}` was not found in the project."),
                        None,
                    );
                }
            }
            ResolvedPath::Ambiguous { matches, is_dir } => {
                // Ambiguous names never have line citations judged.
                let noun = if *is_dir { "directories" } else { "files" };
                let shown = if matches.len() <= 5 {
                    matches.join(", ")
                } else {
                    format!(
                        "{}, and {} more",
                        matches[..5].join(", "),
                        matches.len() - 5
                    )
                };
                self.push_finding(
                    RealitySeverity::AmbiguousPath,
                    token.to_string(),
                    doc_line,
                    format!(
                        "Ambiguous path `{token}` matches {} {noun}: {shown}.",
                        matches.len()
                    ),
                    None,
                );
            }
            ResolvedPath::Exists {
                path,
                is_file: true,
            } => {
                if let Some((start_line, end_line)) = line_cite
                    && let Some(total_lines) = self.cached_line_count(path)
                {
                    let bad_line = if start_line == 0 || start_line > total_lines {
                        Some(start_line)
                    } else {
                        end_line.filter(|&end| end == 0 || end > total_lines)
                    };
                    if let Some(cited) = bad_line {
                        let message = if total_lines == 0 {
                            format!(
                                "Line citation {cited} in `{token}` is out of range (file is empty)."
                            )
                        } else {
                            format!(
                                "Line citation {cited} in `{token}` is out of range (file has {total_lines} lines)."
                            )
                        };
                        self.push_finding(
                            RealitySeverity::LineOutOfRange,
                            token.to_string(),
                            doc_line,
                            message,
                            None,
                        );
                    }
                }
            }
            ResolvedPath::Exists { is_file: false, .. } => {}
        }
    }

    fn cached_line_count(&mut self, canonical_file: &Path) -> Option<usize> {
        if let Some(&cached) = self.ctx.line_count_cache.get(canonical_file) {
            return cached;
        }
        let counted = count_file_lines_capped(canonical_file);
        self.ctx
            .line_count_cache
            .insert(canonical_file.to_path_buf(), counted);
        counted
    }

    fn check_shell_line(&mut self, raw_line: &str, line: usize) {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return;
        }

        for segment in split_shell_segments(trimmed) {
            if self.is_capped() {
                return;
            }
            let seg = segment.trim().strip_prefix("$ ").unwrap_or(segment.trim());
            if seg.is_empty() || contains_shell_substitution(seg) {
                continue;
            }
            let tokens: Vec<&str> = seg.split_whitespace().collect();
            if tokens.is_empty() {
                continue;
            }
            // Stop checking subsequent segments on the same line after changing directory.
            if tokens[0] == "cd" {
                break;
            }
            match tokens[0] {
                "npm" | "pnpm" => self.check_npm_or_pnpm_command(&tokens, line),
                "yarn" => self.check_yarn_command(&tokens, line),
                "cargo" => self.check_cargo_command(&tokens, line),
                "make" => self.check_make_command(&tokens, line),
                _ => {}
            }
        }
    }

    fn check_npm_or_pnpm_command(&mut self, tokens: &[&str], line: usize) {
        if !self.ctx.manifests.has_package_json {
            return;
        }
        if tokens.len() < 3 || tokens[1] != "run" {
            return;
        }
        let mut idx = 2;
        while idx < tokens.len() {
            let tok = tokens[idx];
            if tok == "--" {
                return;
            }
            if matches!(tok, "-w" | "--workspace" | "--prefix" | "-C" | "--cwd") {
                return;
            }
            if tok.starts_with('-') {
                idx += 1;
                continue;
            }
            let script = sanitize_command_arg(tok);
            let Some(script) = script else {
                return;
            };
            if !self.ctx.manifests.package_scripts.contains(script) {
                let suggestion = closest_match(&self.ctx.manifests.package_scripts, script);
                let display = format!("{} run {script}", tokens[0]);
                self.push_finding(
                    RealitySeverity::UnknownScript,
                    display,
                    line,
                    format!("Script `{script}` was not found in package.json."),
                    suggestion,
                );
            }
            return;
        }
    }

    fn check_yarn_command(&mut self, tokens: &[&str], line: usize) {
        if !self.ctx.manifests.has_package_json || tokens.len() < 2 {
            return;
        }
        let mut idx = 1;
        if tokens[idx] == "run" {
            idx += 1;
        }
        while idx < tokens.len() {
            let tok = tokens[idx];
            if tok == "--" {
                return;
            }
            if matches!(tok, "--cwd" | "-C") {
                return;
            }
            if tok.starts_with('-') {
                idx += 1;
                continue;
            }
            let Some(script) = sanitize_command_arg(tok) else {
                return;
            };
            if tokens[1] != "run" && YARN_BUILTINS.contains(&script) {
                return;
            }
            if !self.ctx.manifests.package_scripts.contains(script) {
                let suggestion = closest_match(&self.ctx.manifests.package_scripts, script);
                let display = format!("yarn {script}");
                self.push_finding(
                    RealitySeverity::UnknownScript,
                    display,
                    line,
                    format!("Script `{script}` was not found in package.json."),
                    suggestion,
                );
            }
            return;
        }
    }

    fn check_cargo_command(&mut self, tokens: &[&str], line: usize) {
        if !self.ctx.manifests.has_cargo_toml || tokens.len() < 3 || tokens[1] != "run" {
            return;
        }
        let mut idx = 2;
        while idx < tokens.len() {
            let tok = tokens[idx];
            if tok == "--" {
                return;
            }
            if tok == "--bin" {
                let Some(&raw_bin) = tokens.get(idx + 1) else {
                    return;
                };
                let Some(bin_name) = sanitize_command_arg(raw_bin) else {
                    return;
                };
                if !self.ctx.manifests.cargo_bins.contains(bin_name) {
                    let suggestion = closest_match(&self.ctx.manifests.cargo_bins, bin_name);
                    let display = format!("cargo run --bin {bin_name}");
                    self.push_finding(
                        RealitySeverity::UnknownScript,
                        display,
                        line,
                        format!("Binary `{bin_name}` was not found in Cargo.toml."),
                        suggestion,
                    );
                }
                return;
            }
            if let Some(raw_bin) = tok.strip_prefix("--bin=") {
                let Some(bin_name) = sanitize_command_arg(raw_bin) else {
                    return;
                };
                if !self.ctx.manifests.cargo_bins.contains(bin_name) {
                    let suggestion = closest_match(&self.ctx.manifests.cargo_bins, bin_name);
                    let display = format!("cargo run --bin {bin_name}");
                    self.push_finding(
                        RealitySeverity::UnknownScript,
                        display,
                        line,
                        format!("Binary `{bin_name}` was not found in Cargo.toml."),
                        suggestion,
                    );
                }
                return;
            }
            idx += 1;
        }
    }

    fn check_make_command(&mut self, tokens: &[&str], line: usize) {
        if !self.ctx.manifests.has_makefile || tokens.len() < 2 {
            return;
        }
        let mut idx = 1;
        while idx < tokens.len() {
            let tok = tokens[idx];
            if tok == "--" {
                return;
            }
            if matches!(tok, "-C" | "-f" | "--directory" | "--file" | "--makefile") {
                return;
            }
            if tok.starts_with('-') || tok.contains('=') {
                idx += 1;
                continue;
            }
            let Some(target) = sanitize_command_arg(tok) else {
                return;
            };
            if target.starts_with('.') {
                return;
            }
            if !self.ctx.manifests.make_targets.contains(target) {
                let suggestion = closest_match(&self.ctx.manifests.make_targets, target);
                let display = format!("make {target}");
                self.push_finding(
                    RealitySeverity::UnknownScript,
                    display,
                    line,
                    format!("Target `{target}` was not found in Makefile."),
                    suggestion,
                );
            }
            return;
        }
    }

    fn check_symbol_token(&mut self, raw: &str, idx: &SymbolIndex, line: usize) {
        if self.ctx.manifests.is_ignored_dep(raw) {
            return;
        }
        let Some(core) = extract_symbol_candidate(raw) else {
            return;
        };

        if self.ctx.manifests.is_ignored_dep(core) || idx.contains(core) {
            return;
        }

        if core.contains("::") {
            let parts: Vec<&str> = core.split("::").collect();
            if parts.iter().any(|p| p.is_empty()) {
                return;
            }
            if IGNORED_QUALIFIED_PREFIXES.contains(&parts[0])
                || self.ctx.manifests.is_ignored_dep(parts[0])
            {
                return;
            }
            let meaningful: Vec<&str> = parts
                .into_iter()
                .filter(|p| !matches!(*p, "crate" | "self" | "super"))
                .collect();
            if meaningful.is_empty() {
                return;
            }
            let last_idx = meaningful.len() - 1;
            let all_known = meaningful.iter().enumerate().all(|(i, seg)| {
                let is_pascal = seg
                    .as_bytes()
                    .first()
                    .map(|b| b.is_ascii_uppercase())
                    .unwrap_or(false);
                if i == last_idx || is_pascal {
                    if IGNORED_SYMBOLS.contains(seg) {
                        true
                    } else {
                        idx.contains(seg)
                    }
                } else {
                    true
                }
            });
            if !all_known {
                self.push_finding(
                    RealitySeverity::UnknownSymbol,
                    raw.to_string(),
                    line,
                    format!("Symbol `{raw}` was not found in the indexed codebase."),
                    None,
                );
            }
            return;
        }

        self.push_finding(
            RealitySeverity::UnknownSymbol,
            raw.to_string(),
            line,
            format!("Symbol `{raw}` was not found in the indexed codebase."),
            None,
        );
    }
}

#[derive(Debug, Default)]
struct Manifests {
    has_package_json: bool,
    package_scripts: HashSet<String>,
    has_cargo_toml: bool,
    cargo_bins: HashSet<String>,
    has_makefile: bool,
    make_targets: HashSet<String>,
    ignored_deps: HashSet<String>,
}

impl Manifests {
    fn is_ignored_dep(&self, name: &str) -> bool {
        self.ignored_deps.contains(name)
            || (name.contains('-') && self.ignored_deps.contains(&name.replace('-', "_")))
    }
}

fn insert_dep_name(set: &mut HashSet<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    set.insert(trimmed.to_string());
    if trimmed.contains('-') {
        set.insert(trimmed.replace('-', "_"));
    }
}

fn load_manifests(canonical_root: &Path, raw_root: &Path) -> Manifests {
    let mut manifests = Manifests::default();

    if let Some(content) =
        read_contained_manifest(canonical_root, raw_root, Path::new("package.json"))
        && let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&content)
    {
        manifests.has_package_json = true;
        if let Some(Value::Object(scripts)) = obj.get("scripts") {
            for key in scripts.keys() {
                manifests.package_scripts.insert(key.clone());
            }
        }
        for dep_section in [
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ] {
            if let Some(Value::Object(deps)) = obj.get(dep_section) {
                for key in deps.keys() {
                    insert_dep_name(&mut manifests.ignored_deps, key);
                }
            }
        }
    }

    if let Some(content) =
        read_contained_manifest(canonical_root, raw_root, Path::new("Cargo.toml"))
    {
        manifests.has_cargo_toml = true;
        let parsed = parse_cargo_toml(&content);
        manifests.cargo_bins.extend(parsed.names);
        for dep in parsed.deps {
            insert_dep_name(&mut manifests.ignored_deps, &dep);
        }

        let mut loaded_members = 0usize;
        for member in parsed.members {
            if loaded_members >= MAX_WORKSPACE_MEMBERS {
                break;
            }
            for member_dir in expand_workspace_member(canonical_root, raw_root, &member) {
                if loaded_members >= MAX_WORKSPACE_MEMBERS {
                    break;
                }
                let member_toml = member_dir.join("Cargo.toml");
                if let Some(member_content) =
                    read_contained_manifest(canonical_root, raw_root, &member_toml)
                {
                    let member_parsed = parse_cargo_toml(&member_content);
                    manifests.cargo_bins.extend(member_parsed.names);
                    for dep in member_parsed.deps {
                        insert_dep_name(&mut manifests.ignored_deps, &dep);
                    }
                    loaded_members += 1;
                }
            }
        }
    }

    if let Some(lock_content) = read_contained_manifest_capped(
        canonical_root,
        raw_root,
        Path::new("Cargo.lock"),
        MAX_LOCKFILE_BYTES,
    ) {
        for dep in parse_cargo_lock_names(&lock_content) {
            insert_dep_name(&mut manifests.ignored_deps, &dep);
        }
    }

    for makefile_name in ["Makefile", "makefile"] {
        if let Some(content) =
            read_contained_manifest(canonical_root, raw_root, Path::new(makefile_name))
        {
            manifests.has_makefile = true;
            manifests
                .make_targets
                .extend(parse_makefile_targets(&content));
        }
    }

    manifests
}

fn read_contained_manifest(
    canonical_root: &Path,
    raw_root: &Path,
    rel_path: &Path,
) -> Option<String> {
    read_contained_manifest_capped(canonical_root, raw_root, rel_path, MAX_MANIFEST_BYTES)
}

fn read_contained_manifest_capped(
    canonical_root: &Path,
    raw_root: &Path,
    rel_path: &Path,
    max_bytes: u64,
) -> Option<String> {
    let ResolvedPath::Exists {
        path,
        is_file: true,
    } = resolve_contained_path(canonical_root, raw_root, &[], rel_path)
    else {
        return None;
    };
    let (file, meta) = open_regular_file_nofollow(&path).ok()?;
    if meta.len() > max_bytes {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(max_bytes + 1).read_to_end(&mut bytes).ok()?;
    if (bytes.len() as u64) > max_bytes {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn expand_workspace_member(canonical_root: &Path, raw_root: &Path, member: &str) -> Vec<PathBuf> {
    let trimmed = member.trim();
    if trimmed.is_empty() || contains_shell_substitution(trimmed) {
        return Vec::new();
    }
    if let Some(prefix) = trimmed.strip_suffix("/*") {
        let ResolvedPath::Exists {
            path: dir_path,
            is_file: false,
        } = resolve_contained_path(canonical_root, raw_root, &[], Path::new(prefix))
        else {
            return Vec::new();
        };
        let Ok(read_dir) = fs::read_dir(&dir_path) else {
            return Vec::new();
        };
        let mut results = Vec::new();
        for entry in read_dir.flatten() {
            if results.len() >= MAX_WORKSPACE_MEMBERS {
                break;
            }
            if let Ok(rel) = entry.path().strip_prefix(canonical_root) {
                results.push(rel.to_path_buf());
            }
        }
        results.sort();
        results
    } else if !trimmed.contains('*') && !trimmed.contains('?') {
        vec![PathBuf::from(trimmed)]
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CargoSection {
    None,
    Package,
    Bin,
    Workspace,
    Deps,
    DepTable,
    Other,
}

#[derive(Debug, Default)]
struct ParsedCargoToml {
    names: Vec<String>,
    members: Vec<String>,
    deps: Vec<String>,
}

fn classify_cargo_section(header: &str) -> (CargoSection, Option<String>) {
    let inner = match header.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        Some(s) => s.trim(),
        None => return (CargoSection::Other, None),
    };
    if header == "[package]" {
        return (CargoSection::Package, None);
    }
    if header == "[[bin]]" {
        return (CargoSection::Bin, None);
    }
    if header == "[workspace]" {
        return (CargoSection::Workspace, None);
    }
    if matches!(
        inner,
        "dependencies" | "dev-dependencies" | "build-dependencies" | "workspace.dependencies"
    ) {
        return (CargoSection::Deps, None);
    }
    for prefix in [
        "dependencies.",
        "dev-dependencies.",
        "build-dependencies.",
        "workspace.dependencies.",
    ] {
        if let Some(rest) = inner.strip_prefix(prefix) {
            let name = rest.split('.').next().unwrap_or("").trim();
            return (
                CargoSection::DepTable,
                unquote_toml_key(name).map(str::to_string),
            );
        }
    }
    if inner.starts_with("target.") {
        for marker in [".dependencies", ".dev-dependencies", ".build-dependencies"] {
            if inner.ends_with(marker) {
                return (CargoSection::Deps, None);
            }
            let with_dot = format!("{marker}.");
            if let Some(pos) = inner.rfind(&with_dot) {
                let rest = &inner[pos + with_dot.len()..];
                let name = rest.split('.').next().unwrap_or("").trim();
                return (
                    CargoSection::DepTable,
                    unquote_toml_key(name).map(str::to_string),
                );
            }
        }
    }
    (CargoSection::Other, None)
}

fn unquote_toml_key(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return (!inner.is_empty()).then_some(inner);
    }
    if let Some(inner) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return (!inner.is_empty()).then_some(inner);
    }
    Some(trimmed)
}

fn parse_cargo_toml(content: &str) -> ParsedCargoToml {
    let mut parsed = ParsedCargoToml::default();
    let mut section = CargoSection::None;
    let mut in_members_array = false;

    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if in_members_array {
            extract_quoted_strings(line, &mut parsed.members);
            if line.contains(']') {
                in_members_array = false;
            }
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let (next_section, dep_name) = classify_cargo_section(line);
            section = next_section;
            if let Some(name) = dep_name {
                parsed.deps.push(name);
            }
            continue;
        }

        match section {
            CargoSection::Package | CargoSection::Bin => {
                if let Some((key, val)) = line.split_once('=')
                    && key.trim() == "name"
                    && let Some(name) = parse_toml_string_literal(val.trim())
                {
                    parsed.names.push(name);
                }
            }
            CargoSection::Workspace => {
                if let Some((key, val)) = line.split_once('=')
                    && key.trim() == "members"
                {
                    let rhs = val.trim();
                    if rhs.starts_with('[') {
                        extract_quoted_strings(rhs, &mut parsed.members);
                        if !rhs.contains(']') {
                            in_members_array = true;
                        }
                    }
                }
            }
            CargoSection::Deps => {
                if let Some((key, val)) = line.split_once('=')
                    && let Some(dep_key) = unquote_toml_key(key)
                {
                    parsed.deps.push(dep_key.to_string());
                    if let Some(pkg_pos) = val.find("package") {
                        let after = val[pkg_pos + "package".len()..].trim_start();
                        if let Some(rhs) = after.strip_prefix('=')
                            && let Some(real_name) = parse_toml_string_literal(rhs.trim_start())
                        {
                            parsed.deps.push(real_name);
                        }
                    }
                }
            }
            CargoSection::DepTable => {
                if let Some((key, val)) = line.split_once('=')
                    && key.trim() == "package"
                    && let Some(real_name) = parse_toml_string_literal(val.trim())
                {
                    parsed.deps.push(real_name);
                }
            }
            CargoSection::None | CargoSection::Other => {}
        }
    }

    parsed
}

fn parse_cargo_lock_names(content: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_package = false;
    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[[package]]";
            continue;
        }
        if in_package
            && let Some((key, val)) = line.split_once('=')
            && key.trim() == "name"
            && let Some(name) = parse_toml_string_literal(val.trim())
        {
            names.push(name);
        }
    }
    names
}

fn strip_toml_comment(line: &str) -> &str {
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (idx, b) in line.bytes().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == b'"' && b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

fn parse_toml_string_literal(val: &str) -> Option<String> {
    let bytes = val.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let end = val[1..].find(quote as char)?;
    Some(val[1..1 + end].to_string())
}

fn extract_quoted_strings(input: &str, out: &mut Vec<String>) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i + 1;
            i = start;
            while i < bytes.len() && bytes[i] != quote {
                if quote == b'"' && bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < bytes.len()
                && let Ok(s) = std::str::from_utf8(&bytes[start..i])
            {
                out.push(s.to_string());
            }
        }
        i += 1;
    }
}

fn parse_makefile_targets(content: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for line in content.lines() {
        let bytes = line.as_bytes();
        if bytes.is_empty() || bytes[0].is_ascii_whitespace() || bytes[0] == b'#' {
            continue;
        }
        let Some(colon_pos) = bytes.iter().position(|&b| b == b':') else {
            continue;
        };
        if bytes.get(colon_pos + 1) == Some(&b'=') {
            continue;
        }
        let lhs = &line[..colon_pos];
        if lhs.contains('#') || lhs.contains('=') {
            continue;
        }
        let mut iter = lhs.split_whitespace();
        let Some(first) = iter.next() else {
            continue;
        };
        if !is_makefile_target_name(first) {
            continue;
        }
        targets.push(first.to_string());
        for extra in iter {
            if is_makefile_target_name(extra) {
                targets.push(extra.to_string());
            }
        }
    }
    targets
}

fn is_makefile_target_name(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

enum ResolvedPath {
    Exists { path: PathBuf, is_file: bool },
    Missing,
    Ambiguous { matches: Vec<String>, is_dir: bool },
    OutOfRoot,
}

#[derive(Debug, Default)]
struct ProjectFileIndex {
    files_by_name: HashMap<OsString, Vec<PathBuf>>,
    rel_files: Vec<PathBuf>,
    dirs_by_name: HashMap<OsString, Vec<PathBuf>>,
    rel_dirs: Vec<PathBuf>,
}

impl ProjectFileIndex {
    fn build(canonical_root: &Path) -> Self {
        let mut idx = Self::default();
        let root_for_filter = canonical_root.to_path_buf();
        let walker = WalkBuilder::new(canonical_root)
            .hidden(false)
            .git_ignore(true)
            .git_global(false)
            .git_exclude(false)
            .follow_links(false)
            .filter_entry(move |entry| {
                if entry.path() == root_for_filter {
                    return true;
                }
                if entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                    return !is_ignored_dir_name(entry.file_name());
                }
                true
            })
            .build();

        let mut seen = 0usize;
        for result in walker {
            let Ok(entry) = result else {
                continue;
            };
            if entry.path() == canonical_root {
                continue;
            }
            let Some(ft) = entry.file_type() else {
                continue;
            };
            // Never index symlinks into the suffix matcher.
            if ft.is_symlink() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(canonical_root) else {
                continue;
            };
            if rel.as_os_str().is_empty() || path_has_ignored_dir(canonical_root, entry.path()) {
                continue;
            }
            if seen >= MAX_PATH_INDEX_FILES {
                break;
            }
            let rel_buf = rel.to_path_buf();
            if ft.is_file() {
                seen += 1;
                if let Some(name) = rel_buf.file_name() {
                    idx.files_by_name
                        .entry(name.to_os_string())
                        .or_default()
                        .push(rel_buf.clone());
                }
                idx.rel_files.push(rel_buf);
            } else if ft.is_dir() {
                seen += 1;
                if let Some(name) = rel_buf.file_name() {
                    idx.dirs_by_name
                        .entry(name.to_os_string())
                        .or_default()
                        .push(rel_buf.clone());
                }
                idx.rel_dirs.push(rel_buf);
            }
        }

        for list in idx.files_by_name.values_mut() {
            list.sort();
        }
        idx.rel_files.sort();
        for list in idx.dirs_by_name.values_mut() {
            list.sort();
        }
        idx.rel_dirs.sort();
        idx
    }

    fn find_matches(&self, raw_path: &str) -> (Vec<PathBuf>, bool) {
        let want_dir = raw_path.ends_with('/');
        let trimmed = raw_path.trim_end_matches('/');
        let target = Path::new(trimmed);
        let comps: Vec<&OsStr> = target
            .components()
            .filter_map(|c| match c {
                Component::Normal(part) => Some(part),
                _ => None,
            })
            .collect();
        if comps.is_empty() {
            return (Vec::new(), want_dir);
        }

        let mut matches: Vec<PathBuf> = if want_dir {
            if comps.len() == 1 {
                self.dirs_by_name.get(comps[0]).cloned().unwrap_or_default()
            } else {
                self.rel_dirs
                    .iter()
                    .filter(|d| d.ends_with(target))
                    .cloned()
                    .collect()
            }
        } else if comps.len() == 1 {
            self.files_by_name
                .get(comps[0])
                .cloned()
                .unwrap_or_default()
        } else {
            self.rel_files
                .iter()
                .filter(|f| f.ends_with(target))
                .cloned()
                .collect()
        };
        matches.sort();
        (matches, want_dir)
    }
}

fn can_match_by_name_or_suffix(raw_path: &str) -> bool {
    if raw_path.is_empty()
        || raw_path.starts_with('/')
        || raw_path.starts_with("./")
        || raw_path.starts_with("../")
    {
        return false;
    }
    let trimmed = raw_path.trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    let mut saw_normal = false;
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(_) => saw_normal = true,
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => return false,
        }
    }
    saw_normal
}

fn format_rel_display(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn resolve_doc_parent_rel(
    canonical_root: &Path,
    raw_root: &Path,
    doc_rel_path: &str,
) -> Vec<OsString> {
    let Some(parent) = Path::new(doc_rel_path).parent() else {
        return Vec::new();
    };
    if parent.as_os_str().is_empty() {
        return Vec::new();
    }
    let ResolvedPath::Exists {
        path,
        is_file: false,
    } = resolve_contained_path(canonical_root, raw_root, &[], parent)
    else {
        return Vec::new();
    };
    let Ok(rel) = path.strip_prefix(canonical_root) else {
        return Vec::new();
    };
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_os_string()),
            _ => None,
        })
        .collect()
}

/// Resolves `rel_target` relative to `base_rel` strictly within `canonical_root`.
/// Walks component-by-component using `symlink_metadata` + `read_link` so neither `..`
/// escapes nor symlinks pointing outside `canonical_root` ever trigger `metadata()`/`read()`
/// outside `canonical_root`.
fn resolve_contained_path(
    canonical_root: &Path,
    raw_root: &Path,
    base_rel: &[OsString],
    rel_target: &Path,
) -> ResolvedPath {
    let mut current_rel: Vec<OsString> = base_rel.to_vec();
    let mut pending: VecDeque<OsString> = VecDeque::new();

    for component in rel_target.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => pending.push_back(part.to_os_string()),
            Component::ParentDir => pending.push_back(OsString::from("..")),
            Component::RootDir | Component::Prefix(_) => return ResolvedPath::OutOfRoot,
        }
    }

    if pending.is_empty() {
        return ResolvedPath::Exists {
            path: canonical_root.to_path_buf(),
            is_file: false,
        };
    }

    let mut symlink_hops = 0usize;
    let mut current_abs = canonical_root.to_path_buf();
    for part in &current_rel {
        current_abs.push(part);
    }

    while let Some(part) = pending.pop_front() {
        if part == "." {
            continue;
        }
        if part == ".." {
            if current_rel.pop().is_none() {
                return ResolvedPath::OutOfRoot;
            }
            current_abs.pop();
            continue;
        }

        let candidate = current_abs.join(&part);
        let meta = match fs::symlink_metadata(&candidate) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Continue lexical validation on remaining components so `missing/../../etc/passwd`
                // is still caught as OutOfRoot without touching anything outside root.
                current_rel.push(part);
                while let Some(rest) = pending.pop_front() {
                    if rest == "." {
                        continue;
                    }
                    if rest == ".." {
                        if current_rel.pop().is_none() {
                            return ResolvedPath::OutOfRoot;
                        }
                    } else {
                        current_rel.push(rest);
                    }
                }
                return ResolvedPath::Missing;
            }
            Err(_) => return ResolvedPath::Missing,
        };

        let ft = meta.file_type();
        if ft.is_symlink() {
            symlink_hops += 1;
            if symlink_hops > MAX_SYMLINK_HOPS {
                return ResolvedPath::Missing;
            }
            let Ok(link_target) = fs::read_link(&candidate) else {
                return ResolvedPath::Missing;
            };
            if link_target.is_absolute() {
                let rel_after_root = if let Ok(rel) = link_target.strip_prefix(canonical_root) {
                    rel
                } else if raw_root != canonical_root
                    && let Ok(rel) = link_target.strip_prefix(raw_root)
                {
                    rel
                } else {
                    return ResolvedPath::OutOfRoot;
                };
                current_rel.clear();
                current_abs = canonical_root.to_path_buf();
                let mut prepended = Vec::new();
                for c in rel_after_root.components() {
                    match c {
                        Component::CurDir => {}
                        Component::Normal(p) => prepended.push(p.to_os_string()),
                        Component::ParentDir => prepended.push(OsString::from("..")),
                        Component::RootDir | Component::Prefix(_) => {
                            return ResolvedPath::OutOfRoot;
                        }
                    }
                }
                for p in prepended.into_iter().rev() {
                    pending.push_front(p);
                }
            } else {
                let mut prepended = Vec::new();
                for c in link_target.components() {
                    match c {
                        Component::CurDir => {}
                        Component::Normal(p) => prepended.push(p.to_os_string()),
                        Component::ParentDir => prepended.push(OsString::from("..")),
                        Component::RootDir | Component::Prefix(_) => {
                            return ResolvedPath::OutOfRoot;
                        }
                    }
                }
                for p in prepended.into_iter().rev() {
                    pending.push_front(p);
                }
            }
            continue;
        }

        if pending.is_empty() {
            if ft.is_file() {
                return ResolvedPath::Exists {
                    path: candidate,
                    is_file: true,
                };
            }
            if ft.is_dir() {
                return ResolvedPath::Exists {
                    path: candidate,
                    is_file: false,
                };
            }
            return ResolvedPath::Missing;
        }

        if !ft.is_dir() {
            return ResolvedPath::Missing;
        }
        current_rel.push(part);
        current_abs = candidate;
    }

    ResolvedPath::Exists {
        path: current_abs,
        is_file: false,
    }
}

fn count_file_lines_capped(canonical_file: &Path) -> Option<usize> {
    let (mut file, meta) = open_regular_file_nofollow(canonical_file).ok()?;
    if meta.len() > MAX_LINE_COUNT_BYTES {
        return None;
    }
    let mut buf = [0u8; LINE_COUNT_CHUNK_BYTES];
    let mut total_read: u64 = 0;
    let mut newlines = 0usize;
    let mut last_byte: Option<u8> = None;

    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total_read += n as u64;
        if total_read > MAX_LINE_COUNT_BYTES {
            return None;
        }
        newlines += buf[..n].iter().filter(|&&b| b == b'\n').count();
        last_byte = Some(buf[n - 1]);
    }

    match last_byte {
        None => Some(0),
        Some(b'\n') => Some(newlines),
        Some(_) => Some(newlines + 1),
    }
}

fn is_external_or_non_file_url(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("//") || lower.contains("://") {
        return true;
    }
    URI_SCHEME_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn contains_shell_substitution(s: &str) -> bool {
    s.contains("$(") || s.contains('`')
}

type LineCitation = (usize, Option<usize>);

fn should_ignore_path_value(path: &str) -> bool {
    path.is_empty()
        || path.chars().any(char::is_control)
        || path.contains('\\')
        || path.contains('*')
        || path.contains('?')
        || path.contains('<')
        || path.contains('>')
        || path.contains('{')
        || path.contains('}')
        || path.contains('$')
        || path.contains("...")
}

fn parse_backtick_path_token(raw: &str) -> Option<(&str, Option<LineCitation>)> {
    if raw.is_empty() || raw.starts_with('-') || raw.starts_with('/') || raw.starts_with('~') {
        return None;
    }
    if is_external_or_non_file_url(raw) || contains_shell_substitution(raw) {
        return None;
    }

    let (path_part, line_cite) = split_path_and_line(raw)?;
    if path_part.is_empty() || path_part == "." || path_part == "./" || path_part == ".." {
        return None;
    }
    // Ignore pure dot-traversal patterns like `../` or `../../` with no target path component.
    if !path_part
        .trim_end_matches('/')
        .split('/')
        .any(|seg| !seg.is_empty() && seg != "." && seg != "..")
    {
        return None;
    }
    if should_ignore_path_value(path_part) {
        return None;
    }
    if path_part.bytes().any(|b| {
        matches!(
            b,
            b';' | b'&'
                | b'|'
                | b'\''
                | b'"'
                | b','
                | b'('
                | b')'
                | b'['
                | b']'
                | b'='
                | b'@'
                | b'!'
                | b'^'
                | b'%'
                | b'#'
                | b':'
        )
    }) {
        return None;
    }

    if path_part.contains('/') {
        let lower = path_part.to_ascii_lowercase();
        if MIME_PREFIXES.iter().any(|prefix| lower.starts_with(prefix)) {
            return None;
        }
        if path_part.starts_with("./")
            || path_part.starts_with("../")
            || path_part.ends_with('/')
            || has_path_extension(path_part)
        {
            return Some((path_part, line_cite));
        }
        return None;
    }

    if has_bare_source_extension(path_part) {
        return Some((path_part, line_cite));
    }

    None
}

fn split_path_and_line(raw: &str) -> Option<(&str, Option<LineCitation>)> {
    if let Some((path_part, frag)) = raw.split_once('#') {
        let cite = parse_line_fragment(frag)?;
        return Some((path_part, Some(cite)));
    }
    if let Some((prefix, last)) = raw.rsplit_once(':') {
        if !last.is_empty() && last.len() <= 9 && last.bytes().all(|b| b.is_ascii_digit()) {
            if let Some((p2, line_str)) = prefix.rsplit_once(':')
                && !line_str.is_empty()
                && line_str.len() <= 9
                && line_str.bytes().all(|b| b.is_ascii_digit())
                && (p2.contains('/') || p2.contains('.'))
            {
                let line = line_str.parse::<usize>().ok()?;
                return Some((p2, Some((line, None))));
            }
            let line = last.parse::<usize>().ok()?;
            return Some((prefix, Some((line, None))));
        }
        return None;
    }
    Some((raw, None))
}

fn parse_line_fragment(frag: &str) -> Option<LineCitation> {
    let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
    if let Some((start_raw, end_raw)) = rest.split_once('-') {
        let start = parse_line_number(start_raw)?;
        let end_digits = end_raw
            .strip_prefix('L')
            .or_else(|| end_raw.strip_prefix('l'))
            .unwrap_or(end_raw);
        let end = parse_line_number(end_digits)?;
        Some((start, Some(end)))
    } else {
        Some((parse_line_number(rest)?, None))
    }
}

fn parse_line_number(s: &str) -> Option<usize> {
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<usize>().ok()
}

fn has_path_extension(path: &str) -> bool {
    let Some(file_name) = path.rsplit('/').next() else {
        return false;
    };
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && !ext.is_empty()
        && ext.len() <= 8
        && ext.as_bytes()[0].is_ascii_alphabetic()
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn has_bare_source_extension(file_name: &str) -> bool {
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() {
        return false;
    }
    let ext_lower = ext.to_ascii_lowercase();
    BARE_PATH_EXTENSIONS.contains(&ext_lower.as_str())
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn split_shell_segments(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b';' | b'|' => {
                segments.push(&line[start..i]);
                if bytes[i] == b'|' && bytes.get(i + 1) == Some(&b'|') {
                    i += 2;
                } else {
                    i += 1;
                }
                start = i;
            }
            b'&' if bytes.get(i + 1) == Some(&b'&') => {
                segments.push(&line[start..i]);
                i += 2;
                start = i;
            }
            _ => i += 1,
        }
    }
    segments.push(&line[start..]);
    segments
}

fn sanitize_command_arg(raw: &str) -> Option<&str> {
    let stop = raw
        .find(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '&' | '|' | '>' | '<' | '(' | ')' | '\'' | '"')
        })
        .unwrap_or(raw.len());
    let arg = &raw[..stop];
    if arg.is_empty()
        || arg.contains('$')
        || arg.contains('*')
        || arg.contains('?')
        || arg.contains('{')
        || arg.contains('}')
        || arg.contains('`')
    {
        return None;
    }
    Some(arg)
}

fn closest_match(candidates: &HashSet<String>, target: &str) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for candidate in candidates {
        if candidate == target {
            return None;
        }
        let dist = levenshtein(candidate, target);
        if dist <= 2 {
            let replace = match best {
                None => true,
                Some((best_dist, best_name)) => {
                    dist < best_dist || (dist == best_dist && candidate.as_str() < best_name)
                }
            };
            if replace {
                best = Some((dist, candidate.as_str()));
            }
        }
    }
    best.map(|(_, s)| s.to_string())
}

fn levenshtein(a: &str, b: &str) -> usize {
    if a == b {
        return 0;
    }
    let b_chars: Vec<char> = b.chars().collect();
    let m = b_chars.len();
    if a.is_empty() {
        return m;
    }
    if m == 0 {
        return a.chars().count();
    }

    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];

    for (i, ca) in a.chars().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[m]
}

fn is_code_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    CODE_EXTENSIONS.contains(&lower.as_str())
}

fn read_and_extract_symbols(canonical_file: &Path) -> Option<Vec<String>> {
    let (file, meta) = open_regular_file_nofollow(canonical_file).ok()?;
    if meta.len() > MAX_SYMBOL_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_SYMBOL_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if (bytes.len() as u64) > MAX_SYMBOL_FILE_BYTES || bytes.contains(&0) {
        return None;
    }
    let source = std::str::from_utf8(&bytes).ok()?;
    Some(extract_declarations(source, canonical_file))
}

fn extract_declarations(source: &str, path: &Path) -> Vec<String> {
    let mut symbols = HashSet::new();

    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && matches!(ext.to_ascii_lowercase().as_str(), "svelte" | "tsx" | "jsx")
        && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && stem.len() >= 3
        && stem.as_bytes()[0].is_ascii_uppercase()
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        symbols.insert(stem.to_string());
    }

    for raw_line in source.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with("/*")
            || trimmed.starts_with("* ")
        {
            continue;
        }
        scan_line_declarations(trimmed, &mut symbols);
    }

    symbols.into_iter().collect()
}

fn scan_line_declarations(line: &str, out: &mut HashSet<String>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        if is_ident_start(bytes[i]) {
            let prev = if i > 0 { Some(bytes[i - 1]) } else { None };
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let valid_prev = match prev {
                None => true,
                Some(b) => !matches!(b, b'.' | b':' | b'*' | b'"' | b'\''),
            };
            if valid_prev
                && DECL_KEYWORDS.contains(&word)
                && i < len
                && matches!(bytes[i], b' ' | b'\t')
            {
                let mut j = i;
                while j < len && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                // Handle Go method receivers: `func (r *Receiver) MethodName(...)`
                if word == "func" && bytes.get(j) == Some(&b'(') {
                    if let Some(close_rel) = bytes[j..].iter().position(|&b| b == b')') {
                        j += close_rel + 1;
                        while j < len && matches!(bytes[j], b' ' | b'\t') {
                            j += 1;
                        }
                    } else {
                        continue;
                    }
                }
                if j < len && is_ident_start(bytes[j]) {
                    let id_start = j;
                    j += 1;
                    while j < len && is_ident_continue(bytes[j]) {
                        j += 1;
                    }
                    let ident = &line[id_start..j];
                    if !IGNORED_DECL_NAMES.contains(&ident) {
                        out.insert(ident.to_string());
                    }
                }
            }
            continue;
        }
        i += 1;
    }
}

fn extract_symbol_candidate(raw: &str) -> Option<&str> {
    let (core, has_parens) = match raw.strip_suffix("()") {
        Some(prefix) => (prefix, true),
        None => (raw, false),
    };
    if core.len() < 4 || IGNORED_SYMBOLS.contains(&core) {
        return None;
    }
    let bytes = core.as_bytes();
    if !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 0usize;
    let mut has_underscore = false;
    let mut has_double_colon = false;
    let mut has_lowercase = false;
    let mut upper_after_first = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' {
            if bytes.get(i + 1) != Some(&b':') {
                return None;
            }
            has_double_colon = true;
            i += 2;
            continue;
        }
        if b == b'_' {
            has_underscore = true;
        } else if b.is_ascii_lowercase() {
            has_lowercase = true;
        } else if b.is_ascii_uppercase() {
            if i > 0 {
                upper_after_first = true;
            }
        } else if !b.is_ascii_digit() {
            return None;
        }
        i += 1;
    }

    // Ignore ALL_CAPS env vars, SQL keywords, and constants.
    if !has_lowercase {
        return None;
    }

    let is_pascal = bytes[0].is_ascii_uppercase() && upper_after_first;
    if has_underscore || has_double_colon || has_parens || is_pascal {
        Some(core)
    } else {
        None
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn node_source_line<'a>(node: &'a AstNode<'a>) -> usize {
    let mut current = Some(node);
    while let Some(n) = current {
        let line = n.data.borrow().sourcepos.start.line;
        if line > 0 {
            return line;
        }
        current = n.parent();
    }
    1
}

fn canonicalize_possibly_deleted(path: &Path) -> Option<PathBuf> {
    if let Ok(c) = fs::canonicalize(path) {
        return Some(c);
    }
    let parent = path.parent()?;
    let name = path.file_name()?;
    Some(fs::canonicalize(parent).ok()?.join(name))
}

fn hash_timestamp(hasher: &mut blake3::Hasher, time: Option<SystemTime>) {
    match time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
        Some(dur) => {
            hasher.update(&dur.as_secs().to_le_bytes());
            hasher.update(&dur.subsec_nanos().to_le_bytes());
        }
        None => {
            hasher.update(b"notime");
        }
    }
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_file(root: &Path, rel: &str, contents: &str) -> PathBuf {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn repo_stamp_changes_on_manifest_edit_without_full_walk() {
        let dir = TempDir::new().unwrap();
        let stamp_initial = compute_repo_stamp(dir.path());
        assert_eq!(stamp_initial.len(), 64);

        write_file(
            dir.path(),
            "package.json",
            r#"{"scripts":{"build":"vite"}}"#,
        );
        let stamp_with_pkg = compute_repo_stamp(dir.path());
        assert_ne!(stamp_initial, stamp_with_pkg);

        write_file(
            dir.path(),
            "package.json",
            r#"{"scripts":{"build":"vite","test":"vitest"}}"#,
        );
        let stamp_updated_pkg = compute_repo_stamp(dir.path());
        assert_ne!(stamp_with_pkg, stamp_updated_pkg);
    }

    #[test]
    fn checks_valid_and_missing_paths_and_ignores_noise() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "src/app.rs", "fn main() {}\n");
        write_file(dir.path(), "docs/guide.md", "hello\n");
        write_file(dir.path(), "scripts/build.sh", "#!/bin/sh\necho hi\n");

        let md = "\
See [guide](guide.md), [broken](nope.md), [ext](https://example.com), [mail](mailto:a@b.com), [frag](#top), [data](data:text/plain,hi).
Backticks: `src/app.rs`, `./scripts/build.sh`, `src/missing.rs`, `src/*.rs`, `--flag`, `<foo>`, `{bar}`, `$HOME`, `...`, `https://example.com/a.rs`, `application/json`, `README`, `foo.md`.
";
        let report = check_document_reality(dir.path(), "docs/index.md", md, "hash1", None);
        let tokens: Vec<(&str, RealitySeverity)> = report
            .findings
            .iter()
            .map(|f| (f.token.as_str(), f.severity))
            .collect();

        assert_eq!(report.missing_paths, 2);
        assert_eq!(report.unresolved_names, 1);
        assert!(tokens.contains(&("nope.md", RealitySeverity::MissingPath)));
        assert!(tokens.contains(&("src/missing.rs", RealitySeverity::MissingPath)));
        assert!(tokens.contains(&("foo.md", RealitySeverity::UnresolvedName)));
        assert!(!tokens.iter().any(|(t, _)| *t == "src/app.rs"));
        assert!(!tokens.iter().any(|(t, _)| *t == "guide.md"));
        assert!(!tokens.iter().any(|(t, _)| *t == "./scripts/build.sh"));
    }

    #[test]
    fn checks_line_citations_colon_and_hash_l() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            "src/math.ts",
            "export const a = 1;\nexport const b = 2;\nexport const c = 3;\n",
        );
        write_file(dir.path(), "src/empty.ts", "");

        let md = "\
Valid: `src/math.ts:2`, `src/math.ts#L1-L3`, [ok](src/math.ts#L3).
Bad: `src/math.ts:0`, `src/math.ts:99`, `src/math.ts#L2-L10`, `src/empty.ts:1`.
";
        let report = check_document_reality(dir.path(), "README.md", md, "hash2", None);
        assert_eq!(report.missing_paths, 0);
        assert_eq!(report.line_errors, 4);
        let bad: HashSet<&str> = report
            .findings
            .iter()
            .filter(|f| f.severity == RealitySeverity::LineOutOfRange)
            .map(|f| f.token.as_str())
            .collect();
        assert!(bad.contains("src/math.ts:0"));
        assert!(bad.contains("src/math.ts:99"));
        assert!(bad.contains("src/math.ts#L2-L10"));
        assert!(bad.contains("src/empty.ts:1"));
    }

    #[test]
    fn flags_parent_escape_and_symlink_escape_as_out_of_root() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        #[cfg(unix)]
        {
            let outside_file = write_file(outside.path(), "secret.txt", "top secret\n");
            std::os::unix::fs::symlink(&outside_file, dir.path().join("escape_abs.rs")).unwrap();
            std::os::unix::fs::symlink("../../etc/passwd", dir.path().join("escape_rel.rs"))
                .unwrap();
            let inside_file = write_file(dir.path(), "src/real.rs", "fn real() {}\n");
            std::os::unix::fs::symlink(&inside_file, dir.path().join("ok_link.rs")).unwrap();
        }
        #[cfg(not(unix))]
        let _ = outside;

        let md = "\
Escape link: [passwd](../../etc/passwd)
Escape backtick: `../../etc/passwd`
Symlink abs: `escape_abs.rs`
Symlink rel: `escape_rel.rs`
Inside link: `ok_link.rs`
";
        let report = check_document_reality(dir.path(), "README.md", md, "hash3", None);
        let out_tokens: HashSet<&str> = report
            .findings
            .iter()
            .filter(|f| f.severity == RealitySeverity::OutOfRoot)
            .map(|f| f.token.as_str())
            .collect();

        assert!(out_tokens.contains("../../etc/passwd"));
        #[cfg(unix)]
        {
            assert!(out_tokens.contains("escape_abs.rs"));
            assert!(out_tokens.contains("escape_rel.rs"));
            assert!(!report.findings.iter().any(|f| f.token == "ok_link.rs"));
        }
        assert_eq!(report.line_errors, 0);
    }

    #[test]
    fn ignores_shell_substitution_harmlessly() {
        let dir = TempDir::new().unwrap();
        let canary = dir.path().join("should_survive.txt");
        write_file(dir.path(), "should_survive.txt", "alive");
        write_file(
            dir.path(),
            "package.json",
            r#"{"scripts":{"build":"vite"}}"#,
        );

        let md = "\
Inline `$(rm -rf /)` and `npm run $(touch pwned)`.
```bash
echo $(rm -rf /)
npm run build && rm $(echo foo)
```
";
        let report = check_document_reality(dir.path(), "README.md", md, "hash4", None);
        assert!(canary.exists());
        assert!(!dir.path().join("pwned").exists());
        assert!(report.findings.is_empty());
    }

    #[test]
    fn validates_manifest_commands_and_suggests_typos() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            "package.json",
            r#"{"scripts":{"build":"vite","check":"svelte-check","test":"vitest"}}"#,
        );
        write_file(
            dir.path(),
            "Cargo.toml",
            r#"
[workspace]
members = ["crates/core", "crates/cli"]
"#,
        );
        write_file(
            dir.path(),
            "crates/core/Cargo.toml",
            r#"
[package]
name = "sample-core"
version = "0.1.0"
"#,
        );
        write_file(
            dir.path(),
            "crates/cli/Cargo.toml",
            r#"
[package]
name = "sample-cli"
version = "0.1.0"

[[bin]]
name = "reader-cli"
path = "src/main.rs"
"#,
        );
        write_file(
            dir.path(),
            "Makefile",
            ".PHONY: lint verify\nlint: ## run lint\n\techo lint\nverify:\n\techo verify\nFOO:=bar\n",
        );

        let md = "\
Valid: `npm run build`, `pnpm run check`, `yarn test`, `yarn install`, `cargo run --bin reader-cli`, `make verify`.

```bash
npm run buid && make verfy
cargo run --bin reader-clii; pnpm run chekc
yarn tst | cat
```
";
        let report = check_document_reality(dir.path(), "README.md", md, "hash5", None);
        assert_eq!(report.unknown_scripts, 5);

        let find = |needle: &str| {
            report
                .findings
                .iter()
                .find(|f| f.token == needle)
                .unwrap_or_else(|| panic!("missing finding for {needle}: {:?}", report.findings))
        };
        assert_eq!(find("npm run buid").suggestion.as_deref(), Some("build"));
        assert_eq!(find("make verfy").suggestion.as_deref(), Some("verify"));
        assert_eq!(
            find("cargo run --bin reader-clii").suggestion.as_deref(),
            Some("reader-cli")
        );
        assert_eq!(find("pnpm run chekc").suggestion.as_deref(), Some("check"));
        assert_eq!(find("yarn tst").suggestion.as_deref(), Some("test"));
    }

    #[test]
    fn symbol_index_build_update_remove_and_doc_check() {
        let dir = TempDir::new().unwrap();
        let file_rs = write_file(
            dir.path(),
            "src/store.rs",
            "pub struct HistoryStore;\npub fn open_store() {}\npub async fn sync_items() {}\n",
        );
        write_file(
            dir.path(),
            "src/Panel.svelte",
            "<script>\nexport function renderPanel() {}\nconst panel_state = {};\n</script>\n",
        );
        // Binary file with NUL byte should be skipped.
        fs::write(dir.path().join("src/bin.rs"), b"pub fn fake_bin() {}\0\x01").unwrap();
        // Ignored dir should be skipped.
        write_file(
            dir.path(),
            "node_modules/pkg/index.js",
            "export function ignored_pkg_fn() {}\n",
        );

        let mut idx = SymbolIndex::build(dir.path());
        assert_eq!(idx.skipped_reason(), None);
        assert!(idx.contains("HistoryStore"));
        assert!(idx.contains("open_store"));
        assert!(idx.contains("sync_items"));
        assert!(idx.contains("renderPanel"));
        assert!(idx.contains("panel_state"));
        assert!(idx.contains("Panel"));
        assert!(!idx.contains("fake_bin"));
        assert!(!idx.contains("ignored_pkg_fn"));

        let md = "\
Known: `HistoryStore`, `HistoryStore::open_store`, `open_store()`, `panel_state`, `Panel`.
Unknown: `ghost_helper()`, `MissingWidget`, `HistoryStore::nonexistent_method`.
Ignored: `SELECT`, `NODE_ENV`, `Rust`, `Markdown`, `HashMap`, `std::path::Path`.
";
        let report_no_idx = check_document_reality(dir.path(), "README.md", md, "hash6b", None);
        assert_eq!(report_no_idx.unknown_symbols, 0);

        let report = check_document_reality(dir.path(), "README.md", md, "hash6", Some(&idx));
        let unknown: HashSet<&str> = report
            .findings
            .iter()
            .filter(|f| f.severity == RealitySeverity::UnknownSymbol)
            .map(|f| f.token.as_str())
            .collect();
        assert_eq!(report.unknown_symbols, 3);
        assert!(unknown.contains("ghost_helper()"));
        assert!(unknown.contains("MissingWidget"));
        assert!(unknown.contains("HistoryStore::nonexistent_method"));

        // Update file: rename open_store -> reopen_store.
        fs::write(
            &file_rs,
            "pub struct HistoryStore;\npub fn reopen_store() {}\n",
        )
        .unwrap();
        idx.update_file(dir.path(), &file_rs);
        assert!(!idx.contains("open_store"));
        assert!(!idx.contains("sync_items"));
        assert!(idx.contains("reopen_store"));
        assert!(idx.contains("HistoryStore"));

        // Delete file and remove from index.
        fs::remove_file(&file_rs).unwrap();
        idx.remove_file(&file_rs);
        assert!(!idx.contains("reopen_store"));
        assert!(!idx.contains("HistoryStore"));
        assert!(idx.contains("renderPanel"));
    }

    #[test]
    fn skips_document_larger_than_max_render_bytes() {
        let dir = TempDir::new().unwrap();
        let big = "a".repeat(MAX_RENDER_BYTES + 1);
        let report = check_document_reality(dir.path(), "BIG.md", &big, "big-hash", None);
        assert!(report.findings.is_empty());
        assert_eq!(report.symbols_skipped.as_deref(), Some("file_too_large"));
        assert_eq!(report.content_hash, "big-hash");
    }

    #[test]
    fn caps_findings_at_max_findings() {
        let dir = TempDir::new().unwrap();
        let mut md = String::new();
        for i in 0..(MAX_FINDINGS + 50) {
            md.push_str(&format!("Missing `src/missing_{i}.rs`.\n"));
        }
        let report = check_document_reality(dir.path(), "MANY.md", &md, "cap-hash", None);
        assert_eq!(report.findings.len(), MAX_FINDINGS);
        assert_eq!(report.missing_paths, MAX_FINDINGS);
    }

    #[test]
    fn backtick_path_falls_back_to_doc_parent_and_rejects_escape() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "docs/local_ref.md", "hi\n");
        let md = "Valid fallback: `local_ref.md`. Escape: `../../etc/passwd`.\n";
        let report = check_document_reality(dir.path(), "docs/index.md", md, "fb-hash", None);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].severity, RealitySeverity::OutOfRoot);
        assert_eq!(report.findings[0].token, "../../etc/passwd");
    }

    #[test]
    fn handles_root_makefile_lowercase_and_cargo_package_bin() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "makefile", "deploy:\n\techo deploy\n");
        write_file(
            dir.path(),
            "Cargo.toml",
            "[package]\nname = \"solo-app\"\nversion = \"0.1.0\"\n",
        );
        let md = "\
Valid: `make deploy`, `cargo run --bin solo-app`.
Invalid: `make deplo`, `cargo run --bin=solo-ap`.
";
        let report = check_document_reality(dir.path(), "README.md", md, "mk-hash", None);
        assert_eq!(report.unknown_scripts, 2);
        let tokens: HashMap<&str, Option<&str>> = report
            .findings
            .iter()
            .map(|f| (f.token.as_str(), f.suggestion.as_deref()))
            .collect();
        assert_eq!(tokens.get("make deplo"), Some(&Some("deploy")));
        assert_eq!(
            tokens.get("cargo run --bin solo-ap"),
            Some(&Some("solo-app"))
        );
    }

    #[test]
    fn matches_bare_names_partial_paths_ambiguity_and_skips_line_checks_on_ambiguous() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            "crates/core/src/lib.rs",
            "pub fn core_fn() {}\n",
        );
        write_file(dir.path(), "src-tauri/src/lib.rs", "pub fn app_fn() {}\n");
        write_file(dir.path(), "src/routes/+page.svelte", "<main>hi</main>\n");

        let md = "\
Unique bare: `+page.svelte`
Unique partial: `routes/+page.svelte`
Ambiguous bare: `lib.rs`
Ambiguous with line: `lib.rs:9999` and `lib.rs#L500`
Ambiguous partial: `src/lib.rs`
Non-boundary partial must miss: `ore/src/lib.rs`
Truly missing: `src/does/not/exist.rs`
";
        let report = check_document_reality(dir.path(), "README.md", md, "amb-hash", None);

        let missing: HashSet<&str> = report
            .findings
            .iter()
            .filter(|f| f.severity == RealitySeverity::MissingPath)
            .map(|f| f.token.as_str())
            .collect();
        let ambiguous: Vec<&RealityFinding> = report
            .findings
            .iter()
            .filter(|f| f.severity == RealitySeverity::AmbiguousPath)
            .collect();

        // Unique bare & partial matches produce zero findings.
        assert!(!missing.contains("+page.svelte"));
        assert!(!missing.contains("routes/+page.svelte"));
        assert!(!ambiguous.iter().any(|f| f.token == "+page.svelte"));

        // Ambiguous names say "ambiguous", not "missing", and never judge line numbers.
        assert_eq!(report.line_errors, 0);
        assert_eq!(report.ambiguous_paths, 4);
        for tok in ["lib.rs", "lib.rs:9999", "lib.rs#L500", "src/lib.rs"] {
            assert!(!missing.contains(tok), "{tok} must not be missing");
            let finding = ambiguous
                .iter()
                .find(|f| f.token == tok)
                .unwrap_or_else(|| panic!("expected ambiguous finding for {tok}"));
            assert!(
                finding.message.to_ascii_lowercase().contains("ambiguous"),
                "expected ambiguous wording: {}",
                finding.message
            );
            assert!(finding.message.contains("crates/core/src/lib.rs"));
            assert!(finding.message.contains("src-tauri/src/lib.rs"));
        }

        // Component boundary mismatch and truly missing path stay MissingPath.
        assert_eq!(report.missing_paths, 2);
        assert!(missing.contains("ore/src/lib.rs"));
        assert!(missing.contains("src/does/not/exist.rs"));
    }

    #[test]
    fn symbol_check_ignores_cargo_and_package_dependency_names() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            "Cargo.toml",
            r#"
[package]
name = "sample-app"
version = "0.1.0"

[dependencies]
tauri-plugin-opener = "2"
aliased_dep = { package = "actual-crate", version = "1" }

[dev-dependencies]
temp_helper = "1"

[target.'cfg(unix)'.dependencies.unix_only_dep]
version = "1"
"#,
        );
        write_file(
            dir.path(),
            "Cargo.lock",
            r#"
[[package]]
name = "miniz_oxide"
version = "0.8.0"

[[package]]
name = "some-locked-crate"
version = "1.0.0"
"#,
        );
        write_file(
            dir.path(),
            "package.json",
            r#"{
  "dependencies": {
    "@codemirror/state": "^6.0.0",
    "highlight_pkg": "^1.0.0"
  },
  "devDependencies": {
    "svelte-check": "^4.0.0"
  }
}"#,
        );
        write_file(dir.path(), "src/app.rs", "pub fn real_fn() {}\n");

        let idx = SymbolIndex::build(dir.path());
        let md = "\
Deps: `tauri_plugin_opener`, `tauri-plugin-opener`, `tauri_plugin_opener::open_url`, `aliased_dep`, `actual_crate`, `temp_helper`, `unix_only_dep`, `miniz_oxide`, `some_locked_crate`, `some_locked_crate::Thing`, `@codemirror/state`, `highlight_pkg`, `svelte_check`.
Real unknown: `ghost_helper()`.
";
        // Off (None): zero symbol findings.
        let report_off = check_document_reality(dir.path(), "README.md", md, "dep-off", None);
        assert_eq!(report_off.unknown_symbols, 0);

        // On: dependency names ignored, real unknown still flagged.
        let report_on = check_document_reality(dir.path(), "README.md", md, "dep-on", Some(&idx));
        assert_eq!(report_on.unknown_symbols, 1);
        assert_eq!(report_on.findings[0].token, "ghost_helper()");
        assert_eq!(
            report_on.findings[0].severity,
            RealitySeverity::UnknownSymbol
        );
    }

    #[test]
    fn ignores_bare_package_dependencies_and_pure_dot_traversal_patterns() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            "package.json",
            r#"{"dependencies":{"highlight.js":"^11.0.0"}}"#,
        );
        let md = "\
Package mention: `highlight.js`.
Abstract traversal docs: `../`, `../../`, `../../../`.
Real escape attack: `../../etc/passwd`.
Real missing path: `src/nope.ts`.
";
        let report = check_document_reality(dir.path(), "README.md", md, "noise-hash", None);
        let tokens: HashSet<&str> = report.findings.iter().map(|f| f.token.as_str()).collect();
        assert!(!tokens.contains("highlight.js"));
        assert!(!tokens.contains("../"));
        assert!(!tokens.contains("../../"));
        assert!(!tokens.contains("../../../"));
        assert!(tokens.contains("../../etc/passwd"));
        assert!(tokens.contains("src/nope.ts"));
        assert_eq!(report.missing_paths, 2);
    }

    #[test]
    fn separates_bare_prose_names_and_reuses_context_across_docs() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "src/real.rs", "fn main() {}\n");

        let doc_a = "\
Bare prose: `plan-final.md`, `CLAUDE.md`, `previewDoc.html`.
Explicit line ref: `missing.rs:42`.
Explicit slash path: `src/lib/compareMock.ts`.
Explicit link: [broken](missing.md).
";
        let doc_b = "Valid ref: `real.rs`, another bare prose: `draft-v2.md`.\n";

        let mut ctx = RealityContext::new(dir.path(), None);
        let r1 = ctx.check("docs/a.md", doc_a, "h1");
        assert_eq!(r1.missing_paths, 3);
        assert_eq!(r1.unresolved_names, 3);
        let find = |report: &RealityReport, tok: &str| {
            report
                .findings
                .iter()
                .find(|f| f.token == tok)
                .map(|f| f.severity)
        };
        assert_eq!(
            find(&r1, "plan-final.md"),
            Some(RealitySeverity::UnresolvedName)
        );
        assert_eq!(
            find(&r1, "CLAUDE.md"),
            Some(RealitySeverity::UnresolvedName)
        );
        assert_eq!(
            find(&r1, "previewDoc.html"),
            Some(RealitySeverity::UnresolvedName)
        );
        assert_eq!(
            find(&r1, "missing.rs:42"),
            Some(RealitySeverity::MissingPath)
        );
        assert_eq!(
            find(&r1, "src/lib/compareMock.ts"),
            Some(RealitySeverity::MissingPath)
        );
        assert_eq!(find(&r1, "missing.md"), Some(RealitySeverity::MissingPath));

        // Second check reuses the lazily populated ProjectFileIndex without error.
        let r2 = ctx.check("docs/b.md", doc_b, "h2");
        assert!(ctx.file_index.is_some());
        assert_eq!(r2.missing_paths, 0);
        assert_eq!(r2.unresolved_names, 1);
        assert_eq!(
            find(&r2, "draft-v2.md"),
            Some(RealitySeverity::UnresolvedName)
        );
        assert_eq!(find(&r2, "real.rs"), None);
    }
}
