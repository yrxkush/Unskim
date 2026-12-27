use std::collections::HashMap;

const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown", "mdx"];

/// Computes a normalized sibling-stack key scoped to `(parent_dir, base_stem)`.
///
/// Returns `Some(scoped_base)` for every Markdown file (`.md`, `.markdown`, `.mdx`) with a
/// non-empty base stem after stripping recognized ISO date prefixes and trailing version/stage
/// suffixes. Use [`compute_directory_stacks`] to collapse singleton keys back to `None`.
pub fn compute_stack_key(rel_path: &str) -> Option<String> {
    let (parent_dir, file_name) = split_parent_and_name(rel_path)?;
    let stem = strip_markdown_extension(file_name)?;
    let lower_stem = stem.to_ascii_lowercase();

    let (_date_offset, without_date) = match parse_iso_date_prefix(&lower_stem) {
        Some((offset, rest)) => (Some(offset), rest),
        None => (None, lower_stem.as_str()),
    };

    let (base_stem, _suffixes) = strip_trailing_suffixes(without_date);
    if base_stem.is_empty() {
        return None;
    }

    if parent_dir.is_empty() {
        Some(base_stem.to_string())
    } else {
        Some(format!("{parent_dir}/{base_stem}"))
    }
}

/// Computes a deterministic ordering rank within a stack (higher = newer / later stage).
pub fn compute_stack_rank(file_name: &str) -> i32 {
    let Some((_, name)) = split_parent_and_name(file_name) else {
        return 0;
    };
    let Some(stem) = strip_markdown_extension(name) else {
        return 0;
    };
    let lower_stem = stem.to_ascii_lowercase();

    let (date_offset, without_date) = match parse_iso_date_prefix(&lower_stem) {
        Some((offset, rest)) => (Some(offset), rest),
        None => (None, lower_stem.as_str()),
    };

    let (_base_stem, suffixes) = strip_trailing_suffixes(without_date);
    suffixes.rank(date_offset)
}

/// Assigns `(stack_key, stack_rank)` across a directory's relative paths, ensuring singletons
/// (keys with fewer than 2 siblings) collapse back to `None` so solo files never show stack chrome.
pub fn compute_directory_stacks(rel_paths: &[String]) -> Vec<(Option<String>, i32)> {
    let mut keys: Vec<Option<String>> = Vec::with_capacity(rel_paths.len());
    let mut counts: HashMap<String, usize> = HashMap::new();

    for path in rel_paths {
        let key = compute_stack_key(path);
        if let Some(ref k) = key {
            *counts.entry(k.clone()).or_insert(0) += 1;
        }
        keys.push(key);
    }

    rel_paths
        .iter()
        .zip(keys)
        .map(|(path, key_opt)| {
            if let Some(key) = key_opt
                && counts.get(&key).copied().unwrap_or(0) >= 2
            {
                let rank = compute_stack_rank(path);
                (Some(key), rank)
            } else {
                (None, 0)
            }
        })
        .collect()
}

fn split_parent_and_name(rel_path: &str) -> Option<(String, &str)> {
    let mut parts: Vec<&str> = rel_path
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    let file_name = parts.pop()?;
    if file_name.is_empty() {
        return None;
    }
    let parent_dir = parts.join("/");
    Some((parent_dir, file_name))
}

fn strip_markdown_extension(file_name: &str) -> Option<&str> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let is_md = MARKDOWN_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed));
    if is_md { Some(stem) } else { None }
}

fn parse_iso_date_prefix(stem: &str) -> Option<(i32, &str)> {
    let bytes = stem.as_bytes();
    if bytes.len() < 12 {
        return None;
    }
    let sep = bytes[4];
    if (sep != b'-' && sep != b'_') || bytes[7] != sep {
        return None;
    }
    let trailing_sep = bytes[10];
    if trailing_sep != b'-' && trailing_sep != b'_' {
        return None;
    }

    let year = parse_fixed_digits(&bytes[0..4])?;
    let month = parse_fixed_digits(&bytes[5..7])?;
    let day = parse_fixed_digits(&bytes[8..10])?;
    if !(1900..=2199).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let rest = stem[11..].trim_start_matches(['-', '_']);
    if rest.is_empty() {
        return None;
    }
    let yymmdd = (year % 100) * 10_000 + month * 100 + day;
    Some((yymmdd, rest))
}

fn parse_fixed_digits(bytes: &[u8]) -> Option<i32> {
    let mut val = 0i32;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val * 10 + i32::from(b - b'0');
    }
    Some(val)
}

#[derive(Debug, Default)]
struct SuffixStats {
    any: bool,
    has_old: bool,
    has_new: bool,
    final_n: Option<i32>,
    updated_n: Option<i32>,
    version: Option<i32>,
    wip_n: Option<i32>,
    draft_n: Option<i32>,
    alt_n: Option<i32>,
    copy_n: Option<i32>,
}

enum SuffixKind {
    Final(i32),
    Updated(i32),
    Version(i32),
    Wip(i32),
    Draft(i32),
    Alt(i32),
    Copy(i32),
    New,
    Old,
}

impl SuffixStats {
    fn record(&mut self, kind: SuffixKind) {
        self.any = true;
        match kind {
            SuffixKind::Final(n) => {
                if self.final_n.is_none() {
                    self.final_n = Some(n);
                }
            }
            SuffixKind::Updated(n) => {
                if self.updated_n.is_none() {
                    self.updated_n = Some(n);
                }
            }
            SuffixKind::Version(n) => {
                if self.version.is_none() {
                    self.version = Some(n);
                }
            }
            SuffixKind::Wip(n) => {
                if self.wip_n.is_none() {
                    self.wip_n = Some(n);
                }
            }
            SuffixKind::Draft(n) => {
                if self.draft_n.is_none() {
                    self.draft_n = Some(n);
                }
            }
            SuffixKind::Alt(n) => {
                if self.alt_n.is_none() {
                    self.alt_n = Some(n);
                }
            }
            SuffixKind::Copy(n) => {
                if self.copy_n.is_none() {
                    self.copy_n = Some(n);
                }
            }
            SuffixKind::New => self.has_new = true,
            SuffixKind::Old => self.has_old = true,
        }
    }

    fn version_score(&self) -> i32 {
        self.version.map_or(0, |v| 100_i32.saturating_mul(v))
    }

    fn rank(&self, date_offset: Option<i32>) -> i32 {
        if !self.any {
            return date_offset.unwrap_or(50);
        }
        if self.has_old {
            return -100;
        }
        if let Some(n) = self.final_n {
            return 10_000_i32
                .saturating_add(self.version_score())
                .saturating_add(n);
        }
        if let Some(n) = self.updated_n {
            return 9_000_i32
                .saturating_add(self.version_score())
                .saturating_add(n);
        }
        if let Some(v) = self.version {
            let base = 100_i32.saturating_mul(v);
            return if self.draft_n.is_some() {
                base.saturating_sub(40)
            } else if self.wip_n.is_some() {
                base.saturating_sub(20)
            } else {
                base
            };
        }
        if self.has_new {
            return 60;
        }
        if let Some(n) = self.wip_n {
            return 20_i32.saturating_add(n);
        }
        if let Some(n) = self.alt_n {
            return 15_i32.saturating_add(n);
        }
        if let Some(n) = self.draft_n {
            return 10_i32.saturating_add(n);
        }
        if let Some(n) = self.copy_n {
            return 5_i32.saturating_add(n);
        }
        date_offset.unwrap_or(50)
    }
}

fn strip_trailing_suffixes(stem: &str) -> (&str, SuffixStats) {
    let mut current = stem;
    let mut stats = SuffixStats::default();

    while let Some((head, tail)) = current.rsplit_once(['-', '_', '.']) {
        let head_trimmed = head.trim_end_matches(['-', '_', '.']);
        if head_trimmed.is_empty() {
            break;
        }
        let Some(kind) = parse_suffix(tail) else {
            break;
        };
        stats.record(kind);
        current = head_trimmed;
    }

    (current, stats)
}

fn parse_suffix(segment: &str) -> Option<SuffixKind> {
    match segment {
        "old" | "backup" | "bak" => return Some(SuffixKind::Old),
        "new" => return Some(SuffixKind::New),
        _ => {}
    }

    if let Some(n) = parse_required_digits_suffix(segment, "ver")
        .or_else(|| parse_required_digits_suffix(segment, "rev"))
        .or_else(|| parse_required_digits_suffix(segment, "v"))
        .or_else(|| parse_required_digits_suffix(segment, "r"))
    {
        return Some(SuffixKind::Version(n));
    }

    if let Some(n) = parse_optional_digits_suffix(segment, "final") {
        return Some(SuffixKind::Final(n));
    }
    if let Some(n) = parse_optional_digits_suffix(segment, "updated")
        .or_else(|| parse_optional_digits_suffix(segment, "fixed"))
    {
        return Some(SuffixKind::Updated(n));
    }
    if let Some(n) = parse_optional_digits_suffix(segment, "wip") {
        return Some(SuffixKind::Wip(n));
    }
    if let Some(n) = parse_optional_digits_suffix(segment, "draft") {
        return Some(SuffixKind::Draft(n));
    }
    if let Some(n) = parse_optional_digits_suffix(segment, "alt") {
        return Some(SuffixKind::Alt(n));
    }
    if let Some(n) = parse_optional_digits_suffix(segment, "copy") {
        return Some(SuffixKind::Copy(n));
    }

    None
}

fn parse_required_digits_suffix(segment: &str, prefix: &str) -> Option<i32> {
    let digits = segment.strip_prefix(prefix)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    parse_capped_number(digits)
}

fn parse_optional_digits_suffix(segment: &str, prefix: &str) -> Option<i32> {
    let digits = segment.strip_prefix(prefix)?;
    if digits.is_empty() {
        return Some(0);
    }
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    parse_capped_number(digits)
}

fn parse_capped_number(digits: &str) -> Option<i32> {
    let value = digits.parse::<u64>().unwrap_or(10_000);
    Some(value.min(10_000) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_plan_versions_and_stages_with_rank_order() {
        let paths = vec![
            "plan-old.md".to_string(),
            "plan-draft.md".to_string(),
            "plan-wip.md".to_string(),
            "plan.md".to_string(),
            "plan-v1.md".to_string(),
            "plan-v2.md".to_string(),
            "plan-updated.md".to_string(),
            "plan-final.md".to_string(),
            "plan-v2-final.md".to_string(),
        ];

        let result = compute_directory_stacks(&paths);
        assert_eq!(result.len(), paths.len());
        for (key, _) in &result {
            assert_eq!(key.as_deref(), Some("plan"));
        }

        let ranks: Vec<i32> = result.iter().map(|(_, r)| *r).collect();
        for pair in ranks.windows(2) {
            assert!(pair[0] < pair[1], "expected ascending ranks, got {ranks:?}");
        }
    }

    #[test]
    fn keeps_bare_numeric_suffixes_separate() {
        let paths = vec![
            "chapter-1.md".to_string(),
            "chapter-2.md".to_string(),
            "phase-1.md".to_string(),
            "phase-2.md".to_string(),
        ];

        assert_eq!(
            compute_stack_key("chapter-1.md").as_deref(),
            Some("chapter-1")
        );
        assert_eq!(
            compute_stack_key("chapter-2.md").as_deref(),
            Some("chapter-2")
        );
        assert_eq!(compute_stack_key("phase-1.md").as_deref(), Some("phase-1"));
        assert_eq!(compute_stack_key("phase-2.md").as_deref(), Some("phase-2"));

        let result = compute_directory_stacks(&paths);
        assert!(result.iter().all(|(k, r)| k.is_none() && *r == 0));
    }

    #[test]
    fn scopes_keys_strictly_per_directory() {
        let paths = vec![
            "dir-a/plan.md".to_string(),
            "dir-b/plan.md".to_string(),
            "skills/alpha/SKILL.md".to_string(),
            "skills/beta/SKILL.md".to_string(),
            "plan.md".to_string(),
        ];

        let result = compute_directory_stacks(&paths);
        assert!(result.iter().all(|(k, r)| k.is_none() && *r == 0));

        assert_eq!(
            compute_stack_key("dir-a\\plan-v2.md").as_deref(),
            Some("dir-a/plan")
        );
        assert_eq!(
            compute_stack_key("dir-a/plan.md").as_deref(),
            Some("dir-a/plan")
        );
    }

    #[test]
    fn groups_iso_date_prefixed_files_and_orders_by_date() {
        let paths = vec![
            "notes/2026-03-01-standup.md".to_string(),
            "notes/2026-03-02-standup.md".to_string(),
            "notes/2026_03_03_standup.markdown".to_string(),
            "notes/2026-03-01-solo.md".to_string(),
        ];

        let result = compute_directory_stacks(&paths);
        assert_eq!(result[0], (Some("notes/standup".to_string()), 260_301));
        assert_eq!(result[1], (Some("notes/standup".to_string()), 260_302));
        assert_eq!(result[2], (Some("notes/standup".to_string()), 260_303));
        assert_eq!(result[3], (None, 0));

        assert!(
            compute_stack_rank("2026-03-02-plan-final.md")
                > compute_stack_rank("2026-03-01-plan-draft.md")
        );
        assert_eq!(compute_stack_rank("2026-03-01-plan-draft.md"), 10);
        assert_eq!(compute_stack_rank("2026-03-02-plan-final.md"), 10_000);
    }

    #[test]
    fn handles_singletons_non_markdown_and_stage_only_names() {
        assert_eq!(compute_stack_key("notes.txt"), None);
        assert_eq!(compute_stack_key(".md"), None);
        assert_eq!(compute_stack_key("draft.md").as_deref(), Some("draft"));
        assert_eq!(
            compute_stack_key("2026-03-01.md").as_deref(),
            Some("2026-03-01")
        );
        assert_eq!(compute_stack_key("plan.v3.mdx").as_deref(), Some("plan"));

        let paths = vec![
            "unique.md".to_string(),
            "notes.txt".to_string(),
            "notes-v2.txt".to_string(),
        ];
        assert_eq!(
            compute_directory_stacks(&paths),
            vec![(None, 0), (None, 0), (None, 0)]
        );
    }

    #[test]
    fn ranks_all_supported_version_and_stage_aliases() {
        assert_eq!(compute_stack_rank("doc-backup.md"), -100);
        assert_eq!(compute_stack_rank("doc-bak.md"), -100);
        assert_eq!(compute_stack_rank("doc-v3.md"), 300);
        assert_eq!(compute_stack_rank("doc-ver3.md"), 300);
        assert_eq!(compute_stack_rank("doc-rev3.md"), 300);
        assert_eq!(compute_stack_rank("doc-r3.md"), 300);
        assert_eq!(compute_stack_rank("doc-fixed.md"), 9_000);
        assert_eq!(compute_stack_rank("doc-v2-draft.md"), 160);
        assert!(compute_stack_rank("doc-v2-draft.md") > compute_stack_rank("doc-v1.md"));
        assert!(compute_stack_rank("doc-v2-draft.md") < compute_stack_rank("doc-v2.md"));
        // Huge suffix number must not overflow i32.
        assert!(compute_stack_rank("doc-v999999999999999.md") > 0);
    }
}
