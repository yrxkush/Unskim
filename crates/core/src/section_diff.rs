use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::diff::{DocumentDiff, compute_diff, diff_stats};
use crate::render::MAX_RENDER_BYTES;

/// Maximum sections allowed per document side before falling back to line diff.
pub const MAX_SECTIONS: usize = 300;

/// Minimum Jaccard token similarity required to match renamed sections in pass 3.
pub const SIMILARITY_THRESHOLD: f64 = 0.35;

/// Similarity below this threshold classifies a matched section as `Rewritten`.
pub const REWRITE_THRESHOLD: f64 = 0.50;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SectionChangeKind {
    Unchanged,
    Moved,
    Edited,
    MovedAndEdited,
    Renamed,
    Rewritten,
    Added,
    Removed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SectionDiffItem {
    pub id: usize,
    pub kind: SectionChangeKind,
    pub heading: String,
    pub old_heading: Option<String>,
    pub level: u8,
    /// 1-based section index in the old document.
    pub old_index: Option<usize>,
    /// 1-based section index in the new document.
    pub new_index: Option<usize>,
    /// 1-based starting line number in the old document.
    pub old_line_start: Option<usize>,
    /// 1-based starting line number in the new document.
    pub new_line_start: Option<usize>,
    /// Body similarity score in `0.0..=1.0`.
    pub similarity: f64,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub old_text: String,
    pub new_text: String,
    /// Populated only when requested (`include_line_diffs == true`) for changed sections.
    pub line_diff: Option<DocumentDiff>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SectionDiffReport {
    pub sections: Vec<SectionDiffItem>,
    pub fell_back_to_line_diff: bool,
    pub fallback_reason: Option<String>,
    /// Count of moved sections (`Moved` and `MovedAndEdited`).
    pub moved_count: usize,
    /// Count of edited sections (`Edited`, `MovedAndEdited`, `Renamed`, and `Rewritten`).
    pub edited_count: usize,
    pub added_count: usize,
    pub removed_count: usize,
    pub unchanged_count: usize,
}

#[derive(Debug, Clone)]
struct ParsedSection {
    heading: String,
    slug: String,
    level: u8,
    line_start: usize,
    /// Normalized raw section text (trailing separator newlines collapsed to a single `\n`).
    normalized_text: String,
    content_hash: [u8; 32],
    /// Sorted unique FNV-1a 64-bit hashes of body words and word bigrams.
    body_tokens: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchPass {
    ExactHash,
    ExactSlug,
    Similarity,
}

#[derive(Debug, Clone, Copy)]
struct MatchedPair {
    old_idx: usize,
    new_idx: usize,
    pass: MatchPass,
    similarity: f64,
}

/// Computes a section-level structural diff between two Markdown snapshots.
///
/// Returns `None` if either snapshot exceeds `MAX_RENDER_BYTES`.
/// When either snapshot contains more than `MAX_SECTIONS`, returns a report with
/// `fell_back_to_line_diff: true` and `fallback_reason: Some("too_many_sections")`.
pub fn compute_section_diff(
    old_bytes: &[u8],
    new_bytes: &[u8],
    include_line_diffs: bool,
) -> Option<SectionDiffReport> {
    if old_bytes.len() > MAX_RENDER_BYTES || new_bytes.len() > MAX_RENDER_BYTES {
        return None;
    }

    let old_text = String::from_utf8_lossy(old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);

    let old_sections = parse_sections(old_text.as_ref());
    let new_sections = parse_sections(new_text.as_ref());

    if old_sections.len() > MAX_SECTIONS || new_sections.len() > MAX_SECTIONS {
        return Some(SectionDiffReport {
            sections: Vec::new(),
            fell_back_to_line_diff: true,
            fallback_reason: Some("too_many_sections".to_string()),
            moved_count: 0,
            edited_count: 0,
            added_count: 0,
            removed_count: 0,
            unchanged_count: 0,
        });
    }

    let mut matched_old = vec![false; old_sections.len()];
    let mut matched_new = vec![false; new_sections.len()];
    let mut pairs: Vec<MatchedPair> = Vec::new();

    // Pass 1: exact normalized section content hash.
    match_exact_hash(
        &old_sections,
        &new_sections,
        &mut matched_old,
        &mut matched_new,
        &mut pairs,
    );

    // Pass 2: exact normalized heading slug.
    match_exact_slug(
        &old_sections,
        &new_sections,
        &mut matched_old,
        &mut matched_new,
        &mut pairs,
    );

    // Pass 3: greedy best-pair Jaccard similarity on word + bigram FNV-1a hashes.
    match_by_similarity(
        &old_sections,
        &new_sections,
        &mut matched_old,
        &mut matched_new,
        &mut pairs,
    );

    // Sort matched pairs by new document order and compute LIS of old indices so
    // inserting or removing sections elsewhere does not falsely flag untouched sections as moved.
    pairs.sort_by_key(|p| p.new_idx);
    let in_order = longest_increasing_old_indices(&pairs);

    let mut old_to_new: Vec<Option<usize>> = vec![None; old_sections.len()];
    let mut new_to_pair: Vec<Option<usize>> = vec![None; new_sections.len()];
    for (pair_pos, pair) in pairs.iter().enumerate() {
        old_to_new[pair.old_idx] = Some(pair.new_idx);
        new_to_pair[pair.new_idx] = Some(pair_pos);
    }

    // Anchor removed sections after the nearest preceding matched old section (or before new[0]).
    let mut removed_before_start: Vec<usize> = Vec::new();
    let mut removed_after_new: Vec<Vec<usize>> = vec![Vec::new(); new_sections.len()];
    let mut last_matched_new: Option<usize> = None;
    for (old_idx, mapped_new) in old_to_new.iter().enumerate() {
        if let Some(new_idx) = *mapped_new {
            last_matched_new = Some(new_idx);
        } else if let Some(anchor) = last_matched_new {
            removed_after_new[anchor].push(old_idx);
        } else {
            removed_before_start.push(old_idx);
        }
    }

    let mut items: Vec<SectionDiffItem> =
        Vec::with_capacity(new_sections.len() + old_sections.len() - pairs.len());
    let mut moved_count = 0usize;
    let mut edited_count = 0usize;
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut unchanged_count = 0usize;

    for old_idx in removed_before_start {
        let item = build_removed_item(
            items.len(),
            old_idx,
            &old_sections[old_idx],
            include_line_diffs,
        );
        removed_count += 1;
        items.push(item);
    }

    for new_idx in 0..new_sections.len() {
        let new_sec = &new_sections[new_idx];
        let item = if let Some(pair_pos) = new_to_pair[new_idx] {
            let pair = pairs[pair_pos];
            let old_sec = &old_sections[pair.old_idx];
            let is_moved = !in_order[pair_pos];

            let kind = match pair.pass {
                MatchPass::ExactHash => {
                    if is_moved {
                        SectionChangeKind::Moved
                    } else {
                        SectionChangeKind::Unchanged
                    }
                }
                MatchPass::ExactSlug => {
                    if pair.similarity < REWRITE_THRESHOLD {
                        SectionChangeKind::Rewritten
                    } else if is_moved {
                        SectionChangeKind::MovedAndEdited
                    } else {
                        SectionChangeKind::Edited
                    }
                }
                MatchPass::Similarity => {
                    if pair.similarity < REWRITE_THRESHOLD {
                        SectionChangeKind::Rewritten
                    } else if is_moved {
                        SectionChangeKind::MovedAndEdited
                    } else {
                        SectionChangeKind::Renamed
                    }
                }
            };

            match kind {
                SectionChangeKind::Unchanged => unchanged_count += 1,
                SectionChangeKind::Moved => moved_count += 1,
                SectionChangeKind::MovedAndEdited => {
                    moved_count += 1;
                    edited_count += 1;
                }
                SectionChangeKind::Edited
                | SectionChangeKind::Renamed
                | SectionChangeKind::Rewritten => edited_count += 1,
                SectionChangeKind::Added | SectionChangeKind::Removed => {}
            }

            let changed = !matches!(
                kind,
                SectionChangeKind::Unchanged | SectionChangeKind::Moved
            );
            let (added_lines, removed_lines) = if changed {
                diff_stats(
                    old_sec.normalized_text.as_bytes(),
                    new_sec.normalized_text.as_bytes(),
                )
            } else {
                (0, 0)
            };
            let line_diff = if changed && include_line_diffs {
                compute_diff(
                    old_sec.normalized_text.as_bytes(),
                    new_sec.normalized_text.as_bytes(),
                )
            } else {
                None
            };
            let old_heading = (old_sec.heading != new_sec.heading).then(|| old_sec.heading.clone());

            SectionDiffItem {
                id: items.len(),
                kind,
                heading: new_sec.heading.clone(),
                old_heading,
                level: new_sec.level,
                old_index: Some(pair.old_idx + 1),
                new_index: Some(new_idx + 1),
                old_line_start: Some(old_sec.line_start),
                new_line_start: Some(new_sec.line_start),
                similarity: pair.similarity.clamp(0.0, 1.0),
                added_lines,
                removed_lines,
                old_text: old_sec.normalized_text.clone(),
                new_text: new_sec.normalized_text.clone(),
                line_diff,
            }
        } else {
            let (added_lines, _) = diff_stats(&[], new_sec.normalized_text.as_bytes());
            let line_diff = if include_line_diffs {
                compute_diff(&[], new_sec.normalized_text.as_bytes())
            } else {
                None
            };
            added_count += 1;
            SectionDiffItem {
                id: items.len(),
                kind: SectionChangeKind::Added,
                heading: new_sec.heading.clone(),
                old_heading: None,
                level: new_sec.level,
                old_index: None,
                new_index: Some(new_idx + 1),
                old_line_start: None,
                new_line_start: Some(new_sec.line_start),
                similarity: 0.0,
                added_lines,
                removed_lines: 0,
                old_text: String::new(),
                new_text: new_sec.normalized_text.clone(),
                line_diff,
            }
        };
        items.push(item);

        for old_idx in &removed_after_new[new_idx] {
            let removed = build_removed_item(
                items.len(),
                *old_idx,
                &old_sections[*old_idx],
                include_line_diffs,
            );
            removed_count += 1;
            items.push(removed);
        }
    }

    Some(SectionDiffReport {
        sections: items,
        fell_back_to_line_diff: false,
        fallback_reason: None,
        moved_count,
        edited_count,
        added_count,
        removed_count,
        unchanged_count,
    })
}

/// Lazily computes a unified/split `DocumentDiff` for a single changed section item.
pub fn compute_section_line_diff(item: &SectionDiffItem) -> Option<DocumentDiff> {
    if matches!(
        item.kind,
        SectionChangeKind::Unchanged | SectionChangeKind::Moved
    ) {
        return None;
    }
    compute_diff(item.old_text.as_bytes(), item.new_text.as_bytes())
}

fn build_removed_item(
    id: usize,
    old_idx: usize,
    old_sec: &ParsedSection,
    include_line_diffs: bool,
) -> SectionDiffItem {
    let (_, removed_lines) = diff_stats(old_sec.normalized_text.as_bytes(), &[]);
    let line_diff = if include_line_diffs {
        compute_diff(old_sec.normalized_text.as_bytes(), &[])
    } else {
        None
    };
    SectionDiffItem {
        id,
        kind: SectionChangeKind::Removed,
        heading: old_sec.heading.clone(),
        old_heading: Some(old_sec.heading.clone()),
        level: old_sec.level,
        old_index: Some(old_idx + 1),
        new_index: None,
        old_line_start: Some(old_sec.line_start),
        new_line_start: None,
        similarity: 0.0,
        added_lines: 0,
        removed_lines,
        old_text: old_sec.normalized_text.clone(),
        new_text: String::new(),
        line_diff,
    }
}

fn match_exact_hash(
    old_sections: &[ParsedSection],
    new_sections: &[ParsedSection],
    matched_old: &mut [bool],
    matched_new: &mut [bool],
    pairs: &mut Vec<MatchedPair>,
) {
    let mut old_by_hash: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
    for (idx, sec) in old_sections.iter().enumerate() {
        old_by_hash.entry(sec.content_hash).or_default().push(idx);
    }

    let mut new_by_hash: HashMap<[u8; 32], VecDeque<usize>> = HashMap::new();
    for (idx, sec) in new_sections.iter().enumerate() {
        new_by_hash
            .entry(sec.content_hash)
            .or_default()
            .push_back(idx);
    }

    for (hash, old_indices) in old_by_hash {
        let Some(mut new_indices) = new_by_hash.remove(&hash) else {
            continue;
        };
        if old_indices.len() == new_indices.len() {
            for (old_idx, new_idx) in old_indices.into_iter().zip(new_indices) {
                matched_old[old_idx] = true;
                matched_new[new_idx] = true;
                pairs.push(MatchedPair {
                    old_idx,
                    new_idx,
                    pass: MatchPass::ExactHash,
                    similarity: 1.0,
                });
            }
        } else {
            for old_idx in old_indices {
                if new_indices.is_empty() {
                    break;
                }
                let best_pos = new_indices
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &new_idx)| old_idx.abs_diff(new_idx))
                    .map(|(pos, _)| pos);
                if let Some(pos) = best_pos
                    && let Some(new_idx) = new_indices.remove(pos)
                {
                    matched_old[old_idx] = true;
                    matched_new[new_idx] = true;
                    pairs.push(MatchedPair {
                        old_idx,
                        new_idx,
                        pass: MatchPass::ExactHash,
                        similarity: 1.0,
                    });
                }
            }
        }
    }
}

fn match_exact_slug(
    old_sections: &[ParsedSection],
    new_sections: &[ParsedSection],
    matched_old: &mut [bool],
    matched_new: &mut [bool],
    pairs: &mut Vec<MatchedPair>,
) {
    let mut old_by_slug: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, sec) in old_sections.iter().enumerate() {
        if !matched_old[idx] && !sec.slug.is_empty() {
            old_by_slug.entry(sec.slug.as_str()).or_default().push(idx);
        }
    }

    let mut new_by_slug: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, sec) in new_sections.iter().enumerate() {
        if !matched_new[idx] && !sec.slug.is_empty() {
            new_by_slug.entry(sec.slug.as_str()).or_default().push(idx);
        }
    }

    // Collect keys in deterministic order so tie-breaking never depends on hash randomization.
    let mut slugs: Vec<&str> = old_by_slug
        .keys()
        .copied()
        .filter(|slug| new_by_slug.contains_key(slug))
        .collect();
    slugs.sort_unstable();

    for slug in slugs {
        let old_indices = &old_by_slug[slug];
        let new_indices = &new_by_slug[slug];
        if old_indices.len() == 1 && new_indices.len() == 1 {
            let old_idx = old_indices[0];
            let new_idx = new_indices[0];
            let similarity = jaccard_sorted(
                &old_sections[old_idx].body_tokens,
                &new_sections[new_idx].body_tokens,
            );
            matched_old[old_idx] = true;
            matched_new[new_idx] = true;
            pairs.push(MatchedPair {
                old_idx,
                new_idx,
                pass: MatchPass::ExactSlug,
                similarity,
            });
            continue;
        }

        // For duplicate headings with the same slug, pair greedily by best body similarity,
        // breaking ties by smallest index distance.
        let mut candidates: Vec<(f64, usize, usize)> =
            Vec::with_capacity(old_indices.len() * new_indices.len());
        for &old_idx in old_indices {
            for &new_idx in new_indices {
                let sim = jaccard_sorted(
                    &old_sections[old_idx].body_tokens,
                    &new_sections[new_idx].body_tokens,
                );
                candidates.push((sim, old_idx, new_idx));
            }
        }
        candidates.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.abs_diff(a.2).cmp(&b.1.abs_diff(b.2)))
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for (sim, old_idx, new_idx) in candidates {
            if matched_old[old_idx] || matched_new[new_idx] {
                continue;
            }
            matched_old[old_idx] = true;
            matched_new[new_idx] = true;
            pairs.push(MatchedPair {
                old_idx,
                new_idx,
                pass: MatchPass::ExactSlug,
                similarity: sim,
            });
        }
    }
}

fn match_by_similarity(
    old_sections: &[ParsedSection],
    new_sections: &[ParsedSection],
    matched_old: &mut [bool],
    matched_new: &mut [bool],
    pairs: &mut Vec<MatchedPair>,
) {
    let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
    for (old_idx, old_sec) in old_sections.iter().enumerate() {
        if matched_old[old_idx] || old_sec.body_tokens.is_empty() {
            continue;
        }
        let n = old_sec.body_tokens.len();
        for (new_idx, new_sec) in new_sections.iter().enumerate() {
            if matched_new[new_idx] || new_sec.body_tokens.is_empty() {
                continue;
            }
            let m = new_sec.body_tokens.len();
            let upper_bound = n.min(m) as f64 / n.max(m) as f64;
            if upper_bound < SIMILARITY_THRESHOLD {
                continue;
            }
            let sim = jaccard_sorted(&old_sec.body_tokens, &new_sec.body_tokens);
            if sim >= SIMILARITY_THRESHOLD {
                candidates.push((sim, old_idx, new_idx));
            }
        }
    }

    candidates.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.abs_diff(a.2).cmp(&b.1.abs_diff(b.2)))
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    for (sim, old_idx, new_idx) in candidates {
        if matched_old[old_idx] || matched_new[new_idx] {
            continue;
        }
        matched_old[old_idx] = true;
        matched_new[new_idx] = true;
        pairs.push(MatchedPair {
            old_idx,
            new_idx,
            pass: MatchPass::Similarity,
            similarity: sim,
        });
    }
}

/// Returns a boolean mask over `pairs` (already sorted by `new_idx`) marking which
/// elements belong to the Longest Increasing Subsequence of `old_idx`.
fn longest_increasing_old_indices(pairs: &[MatchedPair]) -> Vec<bool> {
    let n = pairs.len();
    if n == 0 {
        return Vec::new();
    }

    let mut tails: Vec<usize> = Vec::with_capacity(n);
    let mut prev: Vec<Option<usize>> = vec![None; n];

    for (i, pair) in pairs.iter().enumerate() {
        let pos = tails.partition_point(|&tail_i| pairs[tail_i].old_idx < pair.old_idx);
        if pos > 0 {
            prev[i] = Some(tails[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(i);
        } else {
            tails[pos] = i;
        }
    }

    let mut in_lis = vec![false; n];
    let mut curr = tails.last().copied();
    while let Some(i) = curr {
        in_lis[i] = true;
        curr = prev[i];
    }
    in_lis
}

fn parse_sections(text: &str) -> Vec<ParsedSection> {
    let mut sections: Vec<ParsedSection> = Vec::new();
    let mut open_fence: Option<(char, usize)> = None;

    let mut current_heading: Option<(String, u8, usize, usize, usize)> = None;
    let mut offset = 0usize;

    for (line_no, raw_line) in (1usize..).zip(text.split_inclusive('\n')) {
        let line_start_offset = offset;
        let line_end_offset = offset + raw_line.len();
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if let Some((fence_char, fence_len)) = open_fence {
            if is_fence_close(line, fence_char, fence_len) {
                open_fence = None;
            }
        } else if let Some(fence) = parse_fence_open(line) {
            open_fence = Some(fence);
        } else if let Some((level, heading)) = parse_atx_heading(line) {
            if let Some((prev_heading, prev_level, prev_line, start_byte, body_byte)) =
                current_heading.replace((
                    heading,
                    level,
                    line_no,
                    line_start_offset,
                    line_end_offset,
                ))
            {
                sections.push(build_section(
                    prev_heading,
                    prev_level,
                    prev_line,
                    &text[start_byte..line_start_offset],
                    &text[body_byte..line_start_offset],
                ));
            } else if line_start_offset > 0 {
                let preamble = &text[..line_start_offset];
                if !preamble.trim().is_empty() {
                    sections.push(build_section(
                        "Introduction".to_string(),
                        0,
                        1,
                        preamble,
                        preamble,
                    ));
                }
            }
        }

        offset = line_end_offset;
    }

    if let Some((prev_heading, prev_level, prev_line, start_byte, body_byte)) = current_heading {
        let body_slice = if body_byte <= text.len() {
            &text[body_byte..]
        } else {
            ""
        };
        sections.push(build_section(
            prev_heading,
            prev_level,
            prev_line,
            &text[start_byte..],
            body_slice,
        ));
    } else if !text.trim().is_empty() {
        sections.push(build_section("Introduction".to_string(), 0, 1, text, text));
    }

    sections
}

fn build_section(
    heading: String,
    level: u8,
    line_start: usize,
    raw: &str,
    body: &str,
) -> ParsedSection {
    let normalized_text = normalize_section_text(raw);
    let content_hash = *blake3::hash(normalized_text.as_bytes()).as_bytes();
    let slug = slugify(&heading);
    let body_tokens = tokenize_body(body);
    ParsedSection {
        heading,
        slug,
        level,
        line_start,
        normalized_text,
        content_hash,
        body_tokens,
    }
}

fn normalize_section_text(raw: &str) -> String {
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len() + 1);
    out.push_str(trimmed);
    out.push('\n');
    out
}

fn parse_fence_open(line: &str) -> Option<(char, usize)> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    if spaces > 3 {
        return None;
    }
    let rest = &line[spaces..];
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let fence_len = rest.bytes().take_while(|&b| b == first as u8).count();
    if fence_len < 3 {
        return None;
    }
    let info = &rest[fence_len..];
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, fence_len))
}

fn is_fence_close(line: &str, fence_char: char, fence_len: usize) -> bool {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    if spaces > 3 {
        return false;
    }
    let rest = &line[spaces..];
    let count = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    if count < fence_len {
        return false;
    }
    rest[count..].bytes().all(|b| b == b' ' || b == b'\t')
}

fn parse_atx_heading(line: &str) -> Option<(u8, String)> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    if spaces > 3 {
        return None;
    }
    let rest = &line[spaces..];
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after_hashes = &rest[hashes..];
    let first_after = after_hashes.as_bytes().first().copied()?;
    if first_after != b' ' && first_after != b'\t' {
        return None;
    }

    let mut content = after_hashes.trim_matches([' ', '\t']);
    let trimmed_hashes = content.trim_end_matches('#');
    if trimmed_hashes.len() < content.len() {
        let preceded_by_ws = trimmed_hashes.is_empty()
            || trimmed_hashes.ends_with(' ')
            || trimmed_hashes.ends_with('\t');
        if preceded_by_ws {
            content = trimmed_hashes.trim_end_matches([' ', '\t']);
        }
    }

    Some((hashes as u8, content.to_string()))
}

fn slugify(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn tokenize_body(body: &str) -> Vec<u64> {
    let mut tokens: Vec<u64> = Vec::new();
    let mut word = String::new();
    let mut prev_word = String::new();
    let mut has_prev = false;

    for ch in body.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                word.push(lower);
            }
        } else if !word.is_empty() {
            push_word_and_bigram(&mut tokens, &word, has_prev.then_some(prev_word.as_str()));
            prev_word.clear();
            prev_word.push_str(&word);
            word.clear();
            has_prev = true;
        }
    }
    if !word.is_empty() {
        push_word_and_bigram(&mut tokens, &word, has_prev.then_some(prev_word.as_str()));
    }

    tokens.sort_unstable();
    tokens.dedup();
    tokens
}

fn push_word_and_bigram(tokens: &mut Vec<u64>, word: &str, prev: Option<&str>) {
    tokens.push(fnv1a_hash(word.as_bytes()));
    if let Some(prev_word) = prev {
        let mut h = FNV_OFFSET_BASIS;
        for &b in prev_word.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        h ^= 0;
        h = h.wrapping_mul(FNV_PRIME);
        for &b in word.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
        tokens.push(h);
    }
}

fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut h = FNV_OFFSET_BASIS;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

fn jaccard_sorted(a: &[u64], b: &[u64]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (mut i, mut j) = (0usize, 0usize);
    let mut intersection = 0usize;
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                intersection += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let union = a.len() + b.len() - intersection;
    intersection as f64 / union as f64
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn moved_identical_section_reports_moved_with_zero_line_diff() {
        let old = b"\
## Alpha
First paragraph stays here.

## Beta
Second paragraph stays here.

## Gamma
Third paragraph stays here.

## Delta
Fourth paragraph moves to the top.
";
        let new = b"\
## Delta
Fourth paragraph moves to the top.

## Alpha
First paragraph stays here.

## Beta
Second paragraph stays here.

## Gamma
Third paragraph stays here.
";

        let report = compute_section_diff(old, new, false).unwrap();
        assert!(!report.fell_back_to_line_diff);
        assert_eq!(report.moved_count, 1);
        assert_eq!(report.unchanged_count, 3);
        assert_eq!(report.edited_count, 0);
        assert_eq!(report.added_count, 0);
        assert_eq!(report.removed_count, 0);

        let delta = &report.sections[0];
        assert_eq!(delta.heading, "Delta");
        assert_eq!(delta.kind, SectionChangeKind::Moved);
        assert_eq!(delta.old_index, Some(4));
        assert_eq!(delta.new_index, Some(1));
        assert_eq!(delta.added_lines, 0);
        assert_eq!(delta.removed_lines, 0);
        assert_eq!(delta.similarity, 1.0);
        assert!(delta.line_diff.is_none());
        assert!(compute_section_line_diff(delta).is_none());
    }

    #[test]
    fn inserting_section_at_top_leaves_untouched_sections_unchanged() {
        let old = b"\
## Alpha
Alpha body text.

## Beta
Beta body text.

## Gamma
Gamma body text.
";
        let new = b"\
## New Top
Brand new section inserted above everything.

## Alpha
Alpha body text.

## Beta
Beta body text.

## Gamma
Gamma body text.
";

        let report = compute_section_diff(old, new, false).unwrap();
        assert_eq!(report.added_count, 1);
        assert_eq!(report.moved_count, 0);
        assert_eq!(report.unchanged_count, 3);
        assert_eq!(report.sections[0].heading, "New Top");
        assert_eq!(report.sections[0].kind, SectionChangeKind::Added);
        for sec in &report.sections[1..] {
            assert_eq!(sec.kind, SectionChangeKind::Unchanged);
        }
    }

    #[test]
    fn moved_and_edited_section_detected() {
        let old = b"\
## Alpha
Alpha stays in place.

## Beta
Beta stays in place.

## Gamma
Gamma stays in place.

## Delta
line one keeps steady context
line two keeps steady context
line three keeps steady context
line four keeps steady context
line five mentions sqlite cache
line six keeps steady context
";
        let new = b"\
## Delta
line one keeps steady context
line two keeps steady context
line three keeps steady context
line four keeps steady context
line five mentions postgres pool
line six keeps steady context

## Alpha
Alpha stays in place.

## Beta
Beta stays in place.

## Gamma
Gamma stays in place.
";

        let report = compute_section_diff(old, new, true).unwrap();
        assert_eq!(report.moved_count, 1);
        assert_eq!(report.edited_count, 1);
        assert_eq!(report.unchanged_count, 3);

        let delta = &report.sections[0];
        assert_eq!(delta.heading, "Delta");
        assert_eq!(delta.kind, SectionChangeKind::MovedAndEdited);
        assert!(delta.similarity >= REWRITE_THRESHOLD);
        assert_eq!(delta.added_lines, 1);
        assert_eq!(delta.removed_lines, 1);
        assert!(delta.line_diff.is_some());
    }

    #[test]
    fn renamed_heading_with_mostly_same_body_reports_renamed() {
        let old = b"\
## Getting Started
Install the CLI tool from the local workspace package.
Configure the watched folder inside your desktop settings panel.
Open any markdown report generated by your coding agent.
Review edits carefully before pressing save in the toolbar.
Keep local snapshots safe without any network telemetry.
";
        let new = b"\
## Quickstart Guide
Install the CLI tool from the local workspace package.
Configure the watched folder inside your desktop settings panel.
Open any markdown report generated by your coding agent.
Review edits carefully before pressing save in the editor.
Keep local snapshots safe without any network telemetry.
";

        let report = compute_section_diff(old, new, false).unwrap();
        assert_eq!(report.sections.len(), 1);
        let item = &report.sections[0];
        assert_eq!(item.kind, SectionChangeKind::Renamed);
        assert_eq!(item.heading, "Quickstart Guide");
        assert_eq!(item.old_heading.as_deref(), Some("Getting Started"));
        assert!(item.similarity >= REWRITE_THRESHOLD);
        assert_eq!(report.edited_count, 1);
        assert!(item.line_diff.is_none());
        let lazy = compute_section_line_diff(item).unwrap();
        assert!(lazy.added_lines >= 1);
    }

    #[test]
    fn rewritten_section_with_same_heading_reports_rewritten() {
        let old = b"\
## Architecture
Monolithic server handles cookies, templates, sessions, and cron loops.
Database writes go directly through raw string SQL statements.
";
        let new = b"\
## Architecture
Event-driven desktop core isolates parsing behind strict sandboxing.
SQLite operates in WAL mode with atomic temporary file replacement.
";

        let report = compute_section_diff(old, new, false).unwrap();
        assert_eq!(report.sections.len(), 1);
        let item = &report.sections[0];
        assert_eq!(item.kind, SectionChangeKind::Rewritten);
        assert!(item.similarity < REWRITE_THRESHOLD);
        assert_eq!(report.edited_count, 1);
    }

    #[test]
    fn added_and_removed_sections_preserve_reading_order() {
        let old = b"\
Preamble text before headings.

## Keep
Unchanged content here.

## Old Only
This section gets deleted.

## Tail
Final unchanged section.
";
        let new = b"\
Preamble text before headings.

## Keep
Unchanged content here.

## New Only
This section is freshly written.

## Tail
Final unchanged section.
";

        let report = compute_section_diff(old, new, false).unwrap();
        assert_eq!(report.added_count, 1);
        assert_eq!(report.removed_count, 1);
        assert_eq!(report.unchanged_count, 3);

        let headings: Vec<(&str, SectionChangeKind, u8)> = report
            .sections
            .iter()
            .map(|s| (s.heading.as_str(), s.kind, s.level))
            .collect();
        assert_eq!(
            headings,
            vec![
                ("Introduction", SectionChangeKind::Unchanged, 0),
                ("Keep", SectionChangeKind::Unchanged, 2),
                ("Old Only", SectionChangeKind::Removed, 2),
                ("New Only", SectionChangeKind::Added, 2),
                ("Tail", SectionChangeKind::Unchanged, 2),
            ]
        );
        assert!(report.sections[2].removed_lines >= 2);
        assert!(report.sections[3].added_lines >= 2);
    }

    #[test]
    fn headings_inside_fenced_code_blocks_are_ignored() {
        let doc = b"\
# Real Title
Intro line.

```bash
# bash comment must not split
## another fake heading
```

~~~python
# python comment must not split
### third fake heading
~~~

````markdown
```bash
# nested fence comment must not split
```
# still inside outer 4-backtick fence
````

## Second Real Section
Body after fences.
";

        let report = compute_section_diff(doc, doc, false).unwrap();
        assert_eq!(report.sections.len(), 2);
        assert_eq!(report.sections[0].heading, "Real Title");
        assert_eq!(report.sections[1].heading, "Second Real Section");
        assert_eq!(report.sections[1].new_line_start, Some(21));
    }

    #[test]
    fn over_max_sections_falls_back_to_line_diff() {
        let mut doc = String::new();
        for i in 0..=MAX_SECTIONS {
            writeln!(doc, "## Section {i}\nBody {i}\n").unwrap();
        }
        let report = compute_section_diff(doc.as_bytes(), doc.as_bytes(), false).unwrap();
        assert!(report.fell_back_to_line_diff);
        assert_eq!(report.fallback_reason.as_deref(), Some("too_many_sections"));
        assert!(report.sections.is_empty());
    }

    #[test]
    fn over_max_render_bytes_returns_none() {
        let big = vec![b'a'; MAX_RENDER_BYTES + 1];
        assert!(compute_section_diff(&big, b"# Small\n", false).is_none());
        assert!(compute_section_diff(b"# Small\n", &big, false).is_none());
    }

    #[test]
    fn perf_smoke_200_sections() {
        let mut old = String::new();
        let mut sections: Vec<String> = Vec::with_capacity(200);
        for i in 0..200 {
            let mut body = String::new();
            writeln!(body, "## Module {i}").unwrap();
            for j in 0..6 {
                writeln!(
                    body,
                    "Detail line {j} for module {i} describing deterministic parsing and verification."
                )
                .unwrap();
            }
            body.push('\n');
            old.push_str(&body);
            sections.push(body);
        }

        // Apply a mix of moves, edits, renames, additions, and removals.
        sections.remove(10);
        sections.remove(50);
        sections[20] = sections[20].replace("Detail line 2", "Updated line 2");
        sections[80] = sections[80].replace("## Module 80", "## Renamed Module 80");
        let moved = sections.remove(120);
        sections.insert(5, moved);
        sections.push("## Extra A\nNew module A content.\n\n".to_string());
        sections.push("## Extra B\nNew module B content.\n\n".to_string());
        let new: String = sections.concat();

        let start = Instant::now();
        let report = compute_section_diff(old.as_bytes(), new.as_bytes(), false).unwrap();
        let elapsed = start.elapsed();
        println!(
            "200-section diff elapsed: {:.2} ms (sections={})",
            elapsed.as_secs_f64() * 1000.0,
            report.sections.len()
        );

        assert!(!report.fell_back_to_line_diff);
        assert_eq!(report.moved_count, 1);
        assert_eq!(report.removed_count, 2);
        assert_eq!(report.added_count, 2);
        assert!(elapsed < Duration::from_millis(250));
    }
}
