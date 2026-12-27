use std::borrow::Cow;
use std::collections::HashSet;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ammonia::{Builder, UrlRelative};
use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, format_html, parse_document};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::images::validate_relative_image_path;

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Files strictly larger than 2 MB open as plain text instead of invoking the Markdown parser.
pub const MAX_RENDER_BYTES: usize = 2 * 1024 * 1024;

/// Hard read cap for plain-text fallback (4 MB) so enormous files cannot exhaust memory.
pub const MAX_PLAIN_TEXT_BYTES: u64 = 4 * 1024 * 1024;

const ALLOWED_CODE_CLASSES: &[&str] = &[
    "language-bash",
    "language-c",
    "language-cpp",
    "language-csharp",
    "language-css",
    "language-diff",
    "language-dockerfile",
    "language-go",
    "language-graphql",
    "language-html",
    "language-ini",
    "language-java",
    "language-javascript",
    "language-js",
    "language-json",
    "language-jsx",
    "language-kotlin",
    "language-lua",
    "language-makefile",
    "language-markdown",
    "language-math",
    "language-md",
    "language-mermaid",
    "language-objc",
    "language-objectivec",
    "language-perl",
    "language-php",
    "language-plaintext",
    "language-powershell",
    "language-py",
    "language-python",
    "language-rb",
    "language-rs",
    "language-ruby",
    "language-rust",
    "language-scala",
    "language-scss",
    "language-sh",
    "language-shell",
    "language-sql",
    "language-svelte",
    "language-swift",
    "language-text",
    "language-toml",
    "language-ts",
    "language-tsx",
    "language-txt",
    "language-typescript",
    "language-xml",
    "language-yaml",
    "language-yml",
    "language-zig",
    "language-zsh",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RenderMode {
    Markdown,
    PlainText,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Heading {
    pub level: u8,
    pub text: String,
    #[serde(default)]
    pub slug: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalImageRef {
    pub id: usize,
    pub rel_path: String,
    pub alt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RenderedMarkdown {
    pub html: String,
    pub headings: Vec<Heading>,
    pub has_code_blocks: bool,
    pub has_mermaid: bool,
    #[serde(default)]
    pub has_math: bool,
    #[serde(default)]
    pub front_matter: Option<String>,
    pub local_images: Vec<LocalImageRef>,
    pub blocked_remote_images: usize,
    #[serde(default)]
    pub word_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RenderedDocument {
    pub file_id: u64,
    pub file_name: String,
    pub mode: RenderMode,
    pub html: String,
    pub plain_text: String,
    pub byte_len: u64,
    pub truncated: bool,
    pub headings: Vec<Heading>,
    pub has_code_blocks: bool,
    pub has_mermaid: bool,
    #[serde(default)]
    pub has_math: bool,
    #[serde(default)]
    pub front_matter: Option<String>,
    pub local_images: Vec<LocalImageRef>,
    pub blocked_remote_images: usize,
    #[serde(default)]
    pub word_count: usize,
}

/// Decides between Markdown rendering and plain-text fallback based on `MAX_RENDER_BYTES`.
pub fn render_document_bytes(
    file_id: u64,
    file_name: String,
    bytes: &[u8],
    total_byte_len: u64,
    truncated: bool,
) -> RenderedDocument {
    if total_byte_len > (MAX_RENDER_BYTES as u64) || bytes.len() > MAX_RENDER_BYTES {
        let plain_text = String::from_utf8_lossy(bytes).into_owned();
        let word_count = plain_text.split_whitespace().count();
        return RenderedDocument {
            file_id,
            file_name,
            mode: RenderMode::PlainText,
            html: String::new(),
            plain_text,
            byte_len: total_byte_len,
            truncated,
            headings: Vec::new(),
            has_code_blocks: false,
            has_mermaid: false,
            has_math: false,
            front_matter: None,
            local_images: Vec::new(),
            blocked_remote_images: 0,
            word_count,
        };
    }

    let text = String::from_utf8_lossy(bytes);
    let rendered = render_markdown(&text);
    RenderedDocument {
        file_id,
        file_name,
        mode: RenderMode::Markdown,
        html: rendered.html,
        plain_text: String::new(),
        byte_len: total_byte_len,
        truncated: false,
        headings: rendered.headings,
        has_code_blocks: rendered.has_code_blocks,
        has_mermaid: rendered.has_mermaid,
        has_math: rendered.has_math,
        front_matter: rendered.front_matter,
        local_images: rendered.local_images,
        blocked_remote_images: rendered.blocked_remote_images,
        word_count: rendered.word_count,
    }
}

/// Parses GFM Markdown with `comrak` (`unsafe = false`), neutralizes unsafe/remote/traversal
/// images in the AST, and sanitizes all HTML through `ammonia` with a strict allowlist.
pub fn render_markdown(markdown: &str) -> RenderedMarkdown {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options.extension.footnotes = true;
    options.extension.alerts = true;
    options.extension.math_dollars = true;
    options.extension.math_dollars_block = true;
    options.extension.math_code = true;
    options.extension.front_matter_delimiter = Some("---".to_string());
    options.render.r#unsafe = false;
    options.render.escape = false;

    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &options);

    let nonce = make_render_nonce();
    let mut headings = Vec::new();
    let mut used_slugs = std::collections::HashMap::<String, usize>::new();
    let mut has_code_blocks = false;
    let mut has_mermaid = false;
    let mut has_math = false;
    let mut front_matter: Option<String> = None;
    let mut local_images = Vec::new();
    let mut blocked_remote_images = 0usize;
    let mut pending_slots: Vec<(String, usize, String)> = Vec::new();
    let mut pending_anchors: Vec<String> = Vec::new();
    let mut pending_links: Vec<(&'static str, String)> = Vec::new();
    let mut pending_math: Vec<(bool, String)> = Vec::new();
    let mut word_count = 0usize;

    rewrite_and_inspect_ast(
        root,
        &arena,
        &nonce,
        &mut headings,
        &mut used_slugs,
        &mut has_code_blocks,
        &mut has_mermaid,
        &mut has_math,
        &mut front_matter,
        &mut local_images,
        &mut blocked_remote_images,
        &mut pending_slots,
        &mut pending_anchors,
        &mut pending_links,
        &mut pending_math,
        &mut word_count,
    );

    let mut raw_html = String::new();
    // Formatting into an in-memory String cannot fail.
    let _ = format_html(root, &options, &mut raw_html);

    let sanitized = sanitize_html(&raw_html);
    let with_images = replace_local_image_slots(&sanitized, &nonce, &pending_slots);
    let with_anchors = replace_heading_anchor_slots(&with_images, &nonce, &pending_anchors);
    let with_links = replace_internal_link_slots(&with_anchors, &nonce, &pending_links);
    let with_math = replace_math_slots(&with_links, &nonce, &pending_math);
    let final_html = assign_task_checkbox_indices(&with_math);

    RenderedMarkdown {
        html: final_html,
        headings,
        has_code_blocks,
        has_mermaid,
        has_math,
        front_matter,
        local_images,
        blocked_remote_images,
        word_count,
    }
}

/// Sanitizes arbitrary HTML using the app's strict `ammonia` allowlist.
/// - Disallows `<img>`, `<script>`, `<iframe>`, `<object>`, `<embed>`, `<svg>`, `<style>`, `<form>`.
/// - Strips script/style/SVG inner content completely via `clean_content_tags`.
/// - Allows only `http`, `https`, and `mailto` URL schemes on links; denies relative/protocol-relative URLs.
/// - Forces `rel="noopener noreferrer"` on links.
/// - Allows only an explicit allowlist of `language-*` classes on `<code>`.
/// - Forces any `<input>` to be a disabled checkbox (for GFM task lists).
pub fn sanitize_html(raw_html: &str) -> String {
    let mut builder = Builder::default();

    let allowed_schemes: HashSet<&str> = ["http", "https", "mailto"].into_iter().collect();
    let stripped_content_tags: HashSet<&str> = [
        "script", "style", "iframe", "object", "embed", "svg", "math", "noscript", "template",
        "textarea", "title",
    ]
    .into_iter()
    .collect();

    builder
        .rm_tags(&[
            "img", "form", "button", "select", "option", "video", "audio",
        ])
        .clean_content_tags(stripped_content_tags)
        .url_schemes(allowed_schemes)
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .add_allowed_classes("code", ALLOWED_CODE_CLASSES)
        .add_allowed_classes(
            "div",
            &[
                "markdown-alert",
                "markdown-alert-note",
                "markdown-alert-tip",
                "markdown-alert-important",
                "markdown-alert-warning",
                "markdown-alert-caution",
            ],
        )
        .add_allowed_classes("p", &["markdown-alert-title"])
        .add_allowed_classes("section", &["footnotes"])
        .add_allowed_classes("sup", &["footnote-ref"])
        .add_tags(&["section"])
        .add_tags(&["input"])
        .add_tag_attributes("input", &["checked"])
        .set_tag_attribute_value("input", "type", "checkbox")
        .set_tag_attribute_value("input", "disabled", "");

    builder.clean(raw_html).to_string()
}

#[allow(clippy::too_many_arguments)]
fn rewrite_and_inspect_ast<'a>(
    node: &'a AstNode<'a>,
    arena: &'a Arena<'a>,
    nonce: &str,
    headings: &mut Vec<Heading>,
    used_slugs: &mut std::collections::HashMap<String, usize>,
    has_code_blocks: &mut bool,
    has_mermaid: &mut bool,
    has_math: &mut bool,
    front_matter: &mut Option<String>,
    local_images: &mut Vec<LocalImageRef>,
    blocked_remote_images: &mut usize,
    pending_slots: &mut Vec<(String, usize, String)>,
    pending_anchors: &mut Vec<String>,
    pending_links: &mut Vec<(&'static str, String)>,
    pending_math: &mut Vec<(bool, String)>,
    word_count: &mut usize,
) {
    let mut descend = true;
    let mut data = node.data.borrow_mut();
    match &mut data.value {
        NodeValue::FrontMatter(fm) => {
            if front_matter.is_none() {
                let cleaned = strip_front_matter_delimiters(fm);
                if !cleaned.is_empty() {
                    *front_matter = Some(cleaned);
                }
            }
            descend = false;
        }
        NodeValue::Math(nm) => {
            *has_math = true;
            let math_id = pending_math.len();
            let safe_tex = sanitize_math_source(&nm.literal);
            pending_math.push((nm.display_math, safe_tex));
            data.value = NodeValue::Text(Cow::Owned(format!("MATHSLOT_{nonce}_{math_id}_END")));
            descend = false;
        }
        NodeValue::MathBlock(nmb) => {
            *has_math = true;
            let math_id = pending_math.len();
            let safe_tex = sanitize_math_source(&nmb.literal);
            pending_math.push((true, safe_tex));
            data.value = NodeValue::Paragraph;
            drop(data);
            let tok = arena.alloc(
                NodeValue::Text(Cow::Owned(format!("MATHSLOT_{nonce}_{math_id}_END"))).into(),
            );
            node.append(tok);
            descend = false;
        }
        NodeValue::Text(text) => {
            if !text.starts_with(&format!("HEADANCHOR_{nonce}_"))
                && !text.starts_with(&format!("INTLINK_OPEN_{nonce}_"))
                && !text.starts_with(&format!("INTLINK_CLOSE_{nonce}_"))
            {
                *word_count += text.split_whitespace().count();
            }
        }
        NodeValue::Code(code) => {
            *word_count += code.literal.split_whitespace().count();
        }
        NodeValue::Heading(heading) => {
            let level = heading.level;
            drop(data);
            let text = collect_plain_text(node);
            let slug = slugify_heading(&text, used_slugs);
            let anchor_id = pending_anchors.len();
            pending_anchors.push(slug.clone());
            headings.push(Heading { level, text, slug });
            let marker = arena.alloc(
                NodeValue::Text(Cow::Owned(format!("HEADANCHOR_{nonce}_{anchor_id}_END"))).into(),
            );
            node.prepend(marker);
        }
        NodeValue::Link(link) => {
            let raw_url = link.url.trim().to_string();
            if raw_url.starts_with('#') && raw_url.len() > 1 {
                let anchor_slug = normalize_anchor(raw_url.trim_start_matches('#'));
                let link_id = pending_links.len();
                pending_links.push(("anchor", anchor_slug));
                link.url.clear();
                drop(data);
                let open_tok = arena.alloc(
                    NodeValue::Text(Cow::Owned(format!("INTLINK_OPEN_{nonce}_{link_id}_END")))
                        .into(),
                );
                let close_tok = arena.alloc(
                    NodeValue::Text(Cow::Owned(format!("INTLINK_CLOSE_{nonce}_{link_id}_END")))
                        .into(),
                );
                node.prepend(open_tok);
                node.append(close_tok);
            } else if is_relative_markdown_link(&raw_url) {
                let link_id = pending_links.len();
                pending_links.push(("file", raw_url));
                link.url.clear();
                drop(data);
                let open_tok = arena.alloc(
                    NodeValue::Text(Cow::Owned(format!("INTLINK_OPEN_{nonce}_{link_id}_END")))
                        .into(),
                );
                let close_tok = arena.alloc(
                    NodeValue::Text(Cow::Owned(format!("INTLINK_CLOSE_{nonce}_{link_id}_END")))
                        .into(),
                );
                node.prepend(open_tok);
                node.append(close_tok);
            }
        }
        NodeValue::CodeBlock(cb) => {
            let lang = cb
                .info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if lang == "mermaid" {
                *has_mermaid = true;
            } else if lang == "math" {
                *has_math = true;
            } else {
                *has_code_blocks = true;
                *word_count += cb.literal.split_whitespace().count();
            }
        }
        NodeValue::Image(link) => {
            let raw_url = link.url.trim().to_string();
            drop(data);

            let alt = collect_plain_text(node);
            for child in node.children().collect::<Vec<_>>() {
                child.detach();
            }
            descend = false;

            let replacement = if is_remote_url(&raw_url) {
                *blocked_remote_images += 1;
                if alt.is_empty() {
                    "[remote image blocked]".to_string()
                } else {
                    format!("[remote image blocked: {alt}]")
                }
            } else if has_url_scheme(&raw_url) {
                "[blocked image]".to_string()
            } else {
                match validate_relative_image_path(&raw_url) {
                    Ok((clean_rel, _mime)) => {
                        let id = local_images.len();
                        let rel_path = clean_rel.to_string_lossy().into_owned();
                        local_images.push(LocalImageRef {
                            id,
                            rel_path,
                            alt: alt.clone(),
                        });
                        let token = format!("LOCALIMG_{nonce}_{id}_END");
                        pending_slots.push((token.clone(), id, alt));
                        token
                    }
                    Err(CoreError::PathOutsideRoot) => {
                        "[blocked image: path outside project]".to_string()
                    }
                    Err(CoreError::UnsupportedImageFormat) => {
                        "[blocked image: unsupported format]".to_string()
                    }
                    Err(_) => "[blocked image]".to_string(),
                }
            };

            node.data.borrow_mut().value = NodeValue::Text(Cow::Owned(replacement));
        }
        _ => {}
    }

    if descend {
        let children: Vec<&'a AstNode<'a>> = node.children().collect();
        for child in children {
            rewrite_and_inspect_ast(
                child,
                arena,
                nonce,
                headings,
                used_slugs,
                has_code_blocks,
                has_mermaid,
                has_math,
                front_matter,
                local_images,
                blocked_remote_images,
                pending_slots,
                pending_anchors,
                pending_links,
                pending_math,
                word_count,
            );
        }
    }
}

fn normalize_anchor(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "section".to_string()
    } else {
        out
    }
}

fn slugify_heading(text: &str, used: &mut std::collections::HashMap<String, usize>) -> String {
    let base = normalize_anchor(text);
    let count = used.entry(base.clone()).or_insert(0);
    let slug = if *count == 0 {
        base
    } else {
        format!("{base}-{}", *count)
    };
    *count += 1;
    slug
}

fn is_relative_markdown_link(raw: &str) -> bool {
    if raw.is_empty()
        || raw.contains('\0')
        || raw.starts_with('/')
        || raw.starts_with("//")
        || has_url_scheme(raw)
    {
        return false;
    }
    let path_part = raw.split(['#', '?']).next().unwrap_or("").trim();
    if path_part.is_empty() {
        return false;
    }
    let lower = path_part.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

fn assign_task_checkbox_indices(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    let mut idx = 0usize;
    while let Some(pos) = rest.find("<input ") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(gt_rel) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        let tag = &after[..=gt_rel];
        if tag.contains("type=\"checkbox\"") {
            out.push_str("<input data-task-index=\"");
            out.push_str(&idx.to_string());
            out.push_str("\" ");
            out.push_str(&tag["<input ".len()..]);
            idx += 1;
        } else {
            out.push_str(tag);
        }
        rest = &after[gt_rel + 1..];
    }
    out.push_str(rest);
    out
}

/// Flips only the `task_index`-th GFM task list checkbox (`[ ]` <-> `[x]`) in raw Markdown bytes,
/// skipping fenced code blocks and preserving line endings, spacing, and trailing newline.
pub fn toggle_markdown_task_checkbox(bytes: &[u8], task_index: usize) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = String::with_capacity(text.len());
    let mut in_fence: Option<(char, usize)> = None;
    let mut current_task = 0usize;
    let mut changed = false;

    for segment in text.split_inclusive('\n') {
        let (line, eol) = if let Some(stripped) = segment.strip_suffix("\r\n") {
            (stripped, "\r\n")
        } else if let Some(stripped) = segment.strip_suffix('\n') {
            (stripped, "\n")
        } else {
            (segment, "")
        };

        let trimmed = line.trim_start();
        if let Some(fence_ch) = trimmed.chars().next().filter(|c| *c == '`' || *c == '~') {
            let count = trimmed.chars().take_while(|c| *c == fence_ch).count();
            if count >= 3 {
                match in_fence {
                    None => in_fence = Some((fence_ch, count)),
                    Some((open_ch, open_len))
                        if open_ch == fence_ch
                            && count >= open_len
                            && trimmed[count..].trim().is_empty() =>
                    {
                        in_fence = None;
                    }
                    _ => {}
                }
                out.push_str(line);
                out.push_str(eol);
                continue;
            }
        }

        if in_fence.is_none()
            && let Some(bracket_byte) = find_task_checkbox_byte(line)
        {
            if current_task == task_index {
                let b = line.as_bytes()[bracket_byte + 1];
                let replacement = if b == b' ' { 'x' } else { ' ' };
                out.push_str(&line[..bracket_byte + 1]);
                out.push(replacement);
                out.push_str(&line[bracket_byte + 2..]);
                out.push_str(eol);
                changed = true;
                current_task += 1;
                continue;
            }
            current_task += 1;
        }

        out.push_str(line);
        out.push_str(eol);
    }

    if changed {
        Some(out.into_bytes())
    } else {
        None
    }
}

fn find_task_checkbox_byte(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    // Allow optional leading spaces / blockquote markers.
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'>') {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    if matches!(bytes[i], b'-' | b'*' | b'+') {
        i += 1;
    } else {
        let digits_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == digits_start || i >= bytes.len() || !matches!(bytes[i], b'.' | b')') {
            return None;
        }
        i += 1;
    }
    if i >= bytes.len() || !matches!(bytes[i], b' ' | b'\t') {
        return None;
    }
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i + 2 >= bytes.len() {
        return None;
    }
    if bytes[i] == b'['
        && matches!(bytes[i + 1], b' ' | b'x' | b'X')
        && bytes[i + 2] == b']'
        && (i + 3 == bytes.len() || matches!(bytes[i + 3], b' ' | b'\t'))
    {
        Some(i)
    } else {
        None
    }
}

fn sanitize_math_source(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("javascript:")
        || lower.contains("vbscript:")
        || lower.contains("\\href")
        || lower.contains("\\url")
        || lower.contains("\\htmldata")
        || lower.contains("\\htmlstyle")
        || lower.contains("\\htmlclass")
        || lower.contains("\\htmlid")
    {
        return "[blocked math directive]".to_string();
    }
    raw.to_string()
}

fn strip_front_matter_delimiters(raw: &str) -> String {
    let mut lines: Vec<&str> = raw.lines().collect();
    if let Some(first) = lines.first()
        && first.trim() == "---"
    {
        lines.remove(0);
    }
    if let Some(last) = lines.last()
        && (last.trim() == "---" || last.trim() == "...")
    {
        lines.pop();
    }
    lines.join("\n").trim().to_string()
}

fn replace_math_slots(sanitized: &str, nonce: &str, pending_math: &[(bool, String)]) -> String {
    if pending_math.is_empty() {
        return sanitized.to_string();
    }
    let prefix = format!("MATHSLOT_{nonce}_");
    let mut out = String::with_capacity(sanitized.len());
    let mut rest = sanitized;
    while let Some(pos) = rest.find(&prefix) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        let Some(end_rel) = after.find("_END") else {
            out.push_str(&prefix);
            rest = after;
            continue;
        };
        let id_str = &after[..end_rel];
        if !id_str.is_empty()
            && id_str.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = id_str.parse::<usize>()
            && let Some((display, tex)) = pending_math.get(id)
        {
            out.push_str("<span class=\"math-slot\" data-math-display=\"");
            out.push_str(if *display { "block" } else { "inline" });
            out.push_str("\">");
            out.push_str(&escape_html(tex));
            out.push_str("</span>");
            rest = &after[end_rel + "_END".len()..];
            continue;
        }
        out.push_str(&prefix);
        rest = after;
    }
    out.push_str(rest);
    out
}

fn replace_heading_anchor_slots(sanitized: &str, nonce: &str, anchors: &[String]) -> String {
    if anchors.is_empty() {
        return sanitized.to_string();
    }
    let prefix = format!("HEADANCHOR_{nonce}_");
    let mut out = String::with_capacity(sanitized.len());
    let mut rest = sanitized;
    while let Some(pos) = rest.find(&prefix) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        let Some(end_rel) = after.find("_END") else {
            out.push_str(&prefix);
            rest = after;
            continue;
        };
        let id_str = &after[..end_rel];
        if !id_str.is_empty()
            && id_str.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = id_str.parse::<usize>()
            && let Some(slug) = anchors.get(id)
        {
            out.push_str("<span class=\"heading-anchor\" data-anchor=\"");
            out.push_str(&escape_html(slug));
            out.push_str("\"></span>");
            rest = &after[end_rel + "_END".len()..];
            continue;
        }
        out.push_str(&prefix);
        rest = after;
    }
    out.push_str(rest);
    out
}

fn replace_internal_link_slots(
    sanitized: &str,
    nonce: &str,
    links: &[(&'static str, String)],
) -> String {
    if links.is_empty() {
        return sanitized.to_string();
    }
    let open_prefix = format!("INTLINK_OPEN_{nonce}_");
    let mut out = String::with_capacity(sanitized.len());
    let mut rest = sanitized;
    while let Some(pos) = rest.find(&open_prefix) {
        let before = &rest[..pos];
        let after = &rest[pos + open_prefix.len()..];
        let Some(end_rel) = after.find("_END") else {
            out.push_str(before);
            out.push_str(&open_prefix);
            rest = after;
            continue;
        };
        let id_str = &after[..end_rel];
        if !id_str.is_empty()
            && id_str.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = id_str.parse::<usize>()
            && let Some((kind, target)) = links.get(id)
        {
            let close_tok = format!("INTLINK_CLOSE_{nonce}_{id_str}_END");
            // Replace the enclosing stripped <a>...</a> emitted by ammonia with a safe role="link" span/a.
            if let Some(a_idx) = before.rfind("<a")
                && let Some(gt_rel) = before[a_idx..].find('>')
                && a_idx + gt_rel + 1 == before.len()
            {
                out.push_str(&before[..a_idx]);
                out.push_str("<a role=\"link\" tabindex=\"0\" class=\"internal-md-link\" data-internal-kind=\"");
                out.push_str(kind);
                out.push_str("\" data-internal-target=\"");
                out.push_str(&escape_html(target));
                out.push_str("\">");
                let inner_and_after = &after[end_rel + "_END".len()..];
                if let Some(close_pos) = inner_and_after.find(&close_tok) {
                    out.push_str(&inner_and_after[..close_pos]);
                    rest = &inner_and_after[close_pos + close_tok.len()..];
                } else {
                    rest = inner_and_after;
                }
                continue;
            }
        }
        out.push_str(before);
        out.push_str(&open_prefix);
        rest = after;
    }
    out.push_str(rest);
    out
}

fn replace_local_image_slots(
    sanitized: &str,
    nonce: &str,
    pending_slots: &[(String, usize, String)],
) -> String {
    if pending_slots.is_empty() {
        return sanitized.to_string();
    }

    let prefix = format!("LOCALIMG_{nonce}_");
    let mut out = String::with_capacity(sanitized.len());
    let mut rest = sanitized;

    while let Some(pos) = rest.find(&prefix) {
        out.push_str(&rest[..pos]);
        let after_prefix = &rest[pos + prefix.len()..];
        let Some(end_rel) = after_prefix.find("_END") else {
            out.push_str(&prefix);
            rest = after_prefix;
            continue;
        };
        let id_str = &after_prefix[..end_rel];
        if !id_str.is_empty()
            && id_str.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = id_str.parse::<usize>()
            && let Some((_, _, alt)) = pending_slots.get(id)
        {
            out.push_str("<span class=\"local-image-slot\" data-local-image=\"");
            out.push_str(id_str);
            out.push_str("\">");
            out.push_str(&escape_html(alt));
            out.push_str("</span>");
            rest = &after_prefix[end_rel + "_END".len()..];
            continue;
        }
        out.push_str(&prefix);
        rest = after_prefix;
    }

    out.push_str(rest);
    out
}

fn collect_plain_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for descendant in node.descendants() {
        if std::ptr::eq(descendant, node) {
            continue;
        }
        match &descendant.data.borrow().value {
            NodeValue::Text(text) => out.push_str(text),
            NodeValue::Code(code) => out.push_str(&code.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn is_remote_url(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("//")
}

fn has_url_scheme(raw: &str) -> bool {
    let Some(colon) = raw.find(':') else {
        return false;
    };
    let before_delim = raw
        .find(['/', '?', '#'])
        .map(|idx| colon < idx)
        .unwrap_or(true);
    before_delim
        && raw[..colon]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        && colon > 0
}

fn make_render_nonce() -> String {
    let seq = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let a = RandomState::new().hash_one(("img-slot-a", seq, nanos));
    let b = RandomState::new().hash_one(("img-slot-b", seq.wrapping_mul(31), !nanos));
    format!("{a:016x}{b:016x}{seq:08x}")
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_task_checkbox_preserves_crlf_and_skips_code_fences() {
        let md = b"# Tasks\r\n\r\n```md\r\n- [ ] fake inside fence\r\n```\r\n\r\n- [ ] First\r\n- [x] Second";
        let toggled0 = toggle_markdown_task_checkbox(md, 0).expect("task 0 must toggle");
        assert_eq!(
            String::from_utf8(toggled0.clone()).unwrap(),
            "# Tasks\r\n\r\n```md\r\n- [ ] fake inside fence\r\n```\r\n\r\n- [x] First\r\n- [x] Second"
        );
        let toggled1 = toggle_markdown_task_checkbox(&toggled0, 1).expect("task 1 must toggle");
        assert_eq!(
            String::from_utf8(toggled1).unwrap(),
            "# Tasks\r\n\r\n```md\r\n- [ ] fake inside fence\r\n```\r\n\r\n- [x] First\r\n- [ ] Second"
        );
        assert!(toggle_markdown_task_checkbox(md, 5).is_none());

        let html = render_markdown("- [ ] One\n- [x] Two\n").html;
        assert!(html.contains("data-task-index=\"0\""));
        assert!(html.contains("data-task-index=\"1\""));
    }

    #[test]
    fn renders_heading_anchors_internal_links_and_word_count() {
        let md = "# Intro\n\nSee [details](other.md#sub) and [jump](#intro).\n\n## Intro\n\nFour words right here.";
        let rendered = render_markdown(md);
        assert_eq!(rendered.headings.len(), 2);
        assert_eq!(rendered.headings[0].slug, "intro");
        assert_eq!(rendered.headings[1].slug, "intro-1");
        assert!(rendered.html.contains("data-anchor=\"intro\""));
        assert!(rendered.html.contains("data-anchor=\"intro-1\""));
        assert!(rendered.html.contains("data-internal-kind=\"file\""));
        assert!(
            rendered
                .html
                .contains("data-internal-target=\"other.md#sub\"")
        );
        assert!(rendered.html.contains("data-internal-kind=\"anchor\""));
        assert!(rendered.html.contains("data-internal-target=\"intro\""));
        assert!(!rendered.html.contains("INTLINK_"));
        assert!(!rendered.html.contains("HEADANCHOR_"));
        assert!(
            rendered.word_count >= 10 && rendered.word_count <= 14,
            "word_count={}",
            rendered.word_count
        );
    }

    #[test]
    fn renders_gfm_features_code_and_mermaid() {
        let md = r#"# Title

| A | B |
|---|---|
| 1 | ~~2~~ |

- [x] Done
- [ ] Todo

Visit https://example.com or [docs](https://example.com/guide).

```rust
fn main() {}
```

```mermaid
flowchart TD
    A --> B
```
"#;
        let rendered = render_markdown(md);
        assert!(rendered.html.contains("<table>"));
        assert!(rendered.html.contains("<del>2</del>"));
        assert!(rendered.html.contains("type=\"checkbox\""));
        assert!(rendered.html.contains("disabled=\"\""));
        assert!(rendered.html.contains("checked=\"\""));
        assert!(rendered.html.contains("rel=\"noopener noreferrer\""));
        assert!(rendered.html.contains("class=\"language-rust\""));
        assert!(rendered.html.contains("class=\"language-mermaid\""));
        assert!(rendered.has_code_blocks);
        assert!(rendered.has_mermaid);
        assert_eq!(rendered.headings.len(), 1);
        assert_eq!(rendered.headings[0].text, "Title");
    }

    #[test]
    fn ammonia_alone_neutralizes_raw_html_vectors() {
        let hostile = r#"
<script>alert(1)</script>
<img src="x" onerror="alert(1)">
<iframe src="https://example.com"></iframe>
<svg onload="alert(1)"><script>alert(1)</script></svg>
<object data="https://example.com/evil.swf"></object>
<embed src="https://example.com/evil.swf">
<style>body{display:none}</style>
<form action="https://evil.example"><input type="text" name="pw"></form>
<a href="javascript:alert(1)">js</a>
<a href="JaVaScRiPt:alert(1)">mixed</a>
<a href="&#106;avascript:alert(1)">entity</a>
<a href="vbscript:msgbox(1)">vb</a>
<a href="data:text/html,<script>alert(1)</script>">data</a>
<a href="file:///etc/passwd">file</a>
<a href="//evil.example/path">proto-rel</a>
<a href="https://example.com" onclick="alert(1)">onclick</a>
<img src="https://example.com/tracker.png">
<code class="language-rust evil-class">x</code>
"#;
        let clean = sanitize_html(hostile);
        let lower = clean.to_ascii_lowercase();
        for forbidden in [
            "<script",
            "<img",
            "<iframe",
            "<svg",
            "<object",
            "<embed",
            "<style",
            "<form",
            "onerror=",
            "onload=",
            "onclick=",
            "javascript:",
            "vbscript:",
            "data:text/html",
            "file://",
            "href=\"//",
            "alert(1)",
            "type=\"text\"",
            "name=\"pw\"",
            "evil-class",
            "tracker.png",
        ] {
            assert!(
                !lower.contains(forbidden),
                "found forbidden fragment {forbidden:?} in sanitized HTML:\n{clean}"
            );
        }
        assert!(clean.contains("href=\"https://example.com\""));
        assert!(clean.contains("rel=\"noopener noreferrer\""));
        assert!(clean.contains("class=\"language-rust\""));
    }

    #[test]
    fn files_over_2mb_open_as_plain_text() {
        let big = "# heading\n".repeat((MAX_RENDER_BYTES / 10) + 1);
        assert!(big.len() > MAX_RENDER_BYTES);
        let doc = render_document_bytes(
            7,
            "large.md".to_string(),
            big.as_bytes(),
            big.len() as u64,
            false,
        );
        assert_eq!(doc.mode, RenderMode::PlainText);
        assert!(doc.html.is_empty());
        assert_eq!(doc.plain_text.len(), big.len());
        assert!(!doc.has_code_blocks);
        assert!(!doc.has_mermaid);
    }

    #[test]
    fn local_image_slot_replaces_only_generated_tokens_and_escapes_alt() {
        let md = "![a <b> < c \"quoted\"](./images/ok.png)";
        let rendered = render_markdown(md);
        assert_eq!(rendered.local_images.len(), 1);
        assert_eq!(rendered.local_images[0].rel_path, "images/ok.png");
        assert!(rendered.html.contains("data-local-image=\"0\""));
        assert!(!rendered.html.contains("<b>"));
        assert!(
            rendered.html.contains("&lt; c &quot;quoted&quot;</span>"),
            "unexpected alt html: {}",
            rendered.html
        );
        assert!(!rendered.html.contains("<img"));
    }
}
