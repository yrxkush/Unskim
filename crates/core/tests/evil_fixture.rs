use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use md_core::images::load_local_image_data_uri;
use md_core::links::{validate_external_url, validate_external_url_info};
use md_core::{
    CommentRow, CommentStatus, CoreError, Database, FileId, FileRegistry, RealitySeverity,
    RenderMode, check_document_reality, classify_document, find_quote_anchor,
    format_comments_for_agent, infer_provenance_for_file, parse_frontmatter_provenance,
    read_sidecar_provenance, render_markdown, scan_project,
};
use tempfile::TempDir;

fn evil_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("evil.md")
}

#[test]
fn evil_fixture_neutralizes_every_attack_vector() {
    let path = evil_fixture_path();
    let source = fs::read_to_string(&path).expect("fixtures/evil.md must exist");
    let rendered = render_markdown(&source);
    let lower = rendered.html.to_ascii_lowercase();

    // Mermaid block stays escaped inert code text before Mermaid strict + DOM sanitizer rendering.
    assert!(rendered.has_mermaid);
    assert!(rendered.html.contains("class=\"language-mermaid\""));
    assert!(rendered.html.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert!(
        rendered.html.contains("&lt;foreignobject&gt;")
            || rendered.html.contains("&lt;foreignObject&gt;")
    );

    // Verify no forbidden tags or scheme attributes exist anywhere in the full HTML.
    for forbidden in [
        "<script",
        "<img",
        "<iframe",
        "<svg",
        "<object",
        "<embed",
        "<style",
        "<form",
        "<input type=\"text\"",
        "href=\"javascript:",
        "href=\"vbscript:",
        "href=\"data:",
        "href=\"file:",
        "href=\"//",
        "tracker.png",
        "pixel.gif",
        "pixel.png",
        "vector.svg",
    ] {
        assert!(
            !lower.contains(forbidden),
            "forbidden output {forbidden:?} found in rendered evil.md:\n{}",
            rendered.html
        );
    }

    // `etc/passwd` may appear only as inert plain code text from the Part 1 Reality Check fixture,
    // never inside any HTML attribute (src/href) or outside `<code>...</code>`.
    let mut without_code = lower.clone();
    while let Some(s) = without_code.find("<code>") {
        if let Some(e_rel) = without_code[s..].find("</code>") {
            without_code.replace_range(s..s + e_rel + "</code>".len(), "");
        } else {
            break;
        }
    }
    assert!(
        !without_code.contains("etc/passwd"),
        "forbidden etc/passwd appeared outside inert <code>:\n{without_code}"
    );

    // Outside the escaped Mermaid code block, no inline event handler strings remain at all.
    let mermaid_start = rendered
        .html
        .find("<code class=\"language-mermaid\">")
        .expect("mermaid block must exist");
    let mermaid_end = rendered.html[mermaid_start..]
        .find("</code></pre>")
        .map(|off| mermaid_start + off + "</code></pre>".len())
        .expect("mermaid block must close");
    let outside_mermaid = format!(
        "{}{}",
        &rendered.html[..mermaid_start],
        &rendered.html[mermaid_end..]
    )
    .to_ascii_lowercase();
    for handler in ["onerror=", "onload=", "onclick=", "javascript:"] {
        assert!(
            !outside_mermaid.contains(handler),
            "forbidden handler {handler:?} found outside escaped mermaid block:\n{outside_mermaid}"
        );
    }

    // Both https:// and schemeless-slash http: remote images must be blocked and counted.
    assert_eq!(rendered.blocked_remote_images, 2);
    assert!(rendered.html.contains("[remote image blocked: remote]"));
    assert!(
        rendered
            .html
            .contains("[remote image blocked: remote-no-slashes]")
    );

    // Traversal, absolute, query-trick, SVG, and javascript: images must never register.
    assert!(
        rendered.local_images.is_empty(),
        "unexpected local_images registered: {:?}",
        rendered.local_images
    );
    assert!(
        rendered
            .html
            .contains("[blocked image: path outside project]")
    );

    // Safe external link survives with rel="noopener noreferrer".
    assert!(
        rendered
            .html
            .contains("href=\"https://example.com/docs?from=fixture\"")
    );
    assert!(rendered.html.contains("rel=\"noopener noreferrer\""));

    // Valid GFM still renders.
    assert!(rendered.has_code_blocks);
    assert!(rendered.html.contains("<table>"));
    assert!(rendered.html.contains("<del>Strike</del>"));
    assert!(rendered.html.contains("class=\"language-rust\""));

    // Part 3: front matter extracted as plain data (never raw HTML), alerts, footnotes, and math neutralized.
    assert!(
        rendered
            .front_matter
            .as_deref()
            .unwrap_or("")
            .contains("author: \"fixture\"")
    );
    assert!(!lower.contains("title: \"<script"));
    assert!(rendered.html.contains("markdown-alert-note"));
    assert!(rendered.html.contains("footnotes"));
    assert!(rendered.has_math);
    assert!(rendered.html.contains("math-slot"));
    assert!(
        rendered
            .html
            .contains("&lt;script&gt;alert(1)&lt;/script&gt;")
    );
}

#[test]
fn evil_fixture_opens_cleanly_through_file_registry() {
    let mut registry = FileRegistry::new();
    let doc = registry
        .open_file(&evil_fixture_path())
        .expect("registry should open fixtures/evil.md");

    assert_eq!(doc.mode, RenderMode::Markdown);
    assert_eq!(doc.file_name, "evil.md");
    assert_eq!(doc.file_id, 1);
    assert!(doc.local_images.is_empty());

    // Re-opening returns the same opaque FileId.
    let doc2 = registry.open_file(&evil_fixture_path()).unwrap();
    assert_eq!(doc2.file_id, doc.file_id);
}

#[test]
fn external_url_validation_blocks_bidi_and_flags_userinfo() {
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,<script>alert(1)</script>",
        "https://example.com/\u{202E}txt.exe",
        "https://example.com/\u{200B}path",
        "https://example.com/\u{FEFF}path",
        "https://example.com/\u{061C}path",
    ] {
        assert!(
            validate_external_url(bad).is_err(),
            "expected rejection for {bad:?}"
        );
    }

    let spoof = validate_external_url_info("https://github.com@evil.example/repo").unwrap();
    assert_eq!(spoof.host.as_deref(), Some("evil.example"));
    assert!(spoof.has_userinfo);
}

#[test]
fn local_image_loader_rejects_traversal_query_and_svg() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("vector.svg"),
        b"<svg onload=alert(1)></svg>",
    )
    .unwrap();

    assert!(matches!(
        load_local_image_data_uri(dir.path(), dir.path(), "../../etc/passwd"),
        Err(CoreError::PathOutsideRoot)
    ));
    assert!(matches!(
        load_local_image_data_uri(dir.path(), dir.path(), "./ok.png?x=1"),
        Err(CoreError::InvalidImagePath(_))
    ));
    assert!(matches!(
        load_local_image_data_uri(dir.path(), dir.path(), "vector.svg"),
        Err(CoreError::UnsupportedImageFormat)
    ));
}

#[test]
fn open_file_with_root_does_not_register_outside_paths() {
    let root = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let secret = outside.path().join("secret.md");
    fs::write(&secret, "# Secret").unwrap();

    let mut registry = FileRegistry::new();
    let err = registry
        .open_file_with_root(&secret, root.path())
        .unwrap_err();
    assert!(matches!(err, CoreError::PathOutsideRoot));
    assert!(registry.canonical_path(FileId(1)).is_none());
}

#[cfg(unix)]
#[test]
fn reload_rejects_post_index_symlink_swap() {
    use std::os::unix::fs::symlink;

    let root = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let doc_path = root.path().join("plan.md");
    let secret = outside.path().join("secret.md");
    fs::write(&doc_path, "# Safe").unwrap();
    fs::write(&secret, "# Outside").unwrap();

    let mut registry = FileRegistry::new();
    let opened = registry
        .open_file_with_root_and_bytes(&doc_path, root.path())
        .unwrap();

    fs::remove_file(&doc_path).unwrap();
    symlink(&secret, &doc_path).unwrap();

    let err = registry
        .reload_if_changed_with_bytes(FileId(opened.document.file_id), Some(root.path()))
        .unwrap_err();
    assert!(matches!(err, CoreError::PathOutsideRoot | CoreError::Io(_)));
}

#[test]
fn comments_skip_code_fence_headings_stay_linear_and_escape_fences() {
    let doc = "# Real heading\n\n```bash\n# shell comment not heading\necho hi\n```\n\nTarget line here.\n";
    let anchor = find_quote_anchor(doc, "Target line here.").unwrap();
    assert_eq!(anchor.heading.as_deref(), Some("Real heading"));

    // Large doc outdated quote must stay fast (linear normalized scan).
    let mut big = String::new();
    for i in 0..4000 {
        big.push_str(&format!("line {i} sample words for anchor scan\n"));
    }
    let t0 = Instant::now();
    assert!(find_quote_anchor(&big, "missing quote\nspanning\nseveral\nlines").is_none());
    assert!(t0.elapsed().as_millis() < 250);

    let formatted = format_comments_for_agent(
        "/repo/`weird`\npath.md",
        &[CommentRow {
            id: 1,
            file_id: 1,
            quote: "hello\nworld".to_string(),
            heading: Some("H1\nFake line".to_string()),
            line_start: Some(1),
            line_end: Some(2),
            body: "Check this.".to_string(),
            status: CommentStatus::Open,
            created_at: 0,
        }],
    )
    .unwrap();
    assert!(formatted.contains("``/repo/`weird` path.md``"));
    assert!(!formatted.contains("Fake line\n"));
    assert!(formatted.contains("> hello\n> world\n"));
}

#[test]
fn search_excludes_muted_projects_and_uses_rowid_index() {
    let active = TempDir::new().unwrap();
    let muted = TempDir::new().unwrap();
    fs::write(active.path().join("live.md"), "# Active\nsharedneedle\n").unwrap();
    fs::write(muted.path().join("quiet.md"), "# Muted\nsharedneedle\n").unwrap();

    let mut db = Database::open_in_memory().unwrap();
    let (p_active, _) = db.add_or_get_project(active.path()).unwrap();
    let (p_muted, _) = db.add_or_get_project(muted.path()).unwrap();
    scan_project(&mut db, p_active.id).unwrap();
    scan_project(&mut db, p_muted.id).unwrap();
    db.backfill_search_for_project(p_active.id).unwrap();
    db.backfill_search_for_project(p_muted.id).unwrap();
    db.set_project_muted(p_muted.id, true).unwrap();

    let hits = db.search_files("sharedneedle", 20).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].file_name, "live.md");

    let recent = db.search_files("", 20).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].file_name, "live.md");
}

#[test]
fn part1_evil_vectors_stay_safe_offline_and_contained() {
    let source = fs::read_to_string(evil_fixture_path()).expect("fixtures/evil.md must exist");
    let rendered = render_markdown(&source);
    assert!(
        !rendered.html.contains("data-line-start=\"9999\""),
        "forged data-line-start survived sanitization:\n{}",
        rendered.html
    );
    assert!(
        !rendered.html.to_ascii_lowercase().contains("onclick="),
        "forged onclick survived sanitization:\n{}",
        rendered.html
    );

    // Frontmatter provenance keeps XSS text strictly as plain data (never interpreted as HTML).
    let fm = "agent: \"<script>alert(1)</script>\"\nprompt: \"<img src=x onerror=alert(1)>\"";
    let parsed_fm = parse_frontmatter_provenance(fm).expect("frontmatter provenance should parse");
    assert_eq!(
        parsed_fm.agent.as_deref(),
        Some("<script>alert(1)</script>")
    );

    // Sidecar symlink escape and >64 KiB oversized sidecar must be rejected cleanly.
    let root = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let doc = root.path().join("plan.md");
    fs::write(&doc, "# Plan\n").unwrap();
    let secret_json = outside.path().join("secret.json");
    fs::write(&secret_json, r#"{"agent":"attacker"}"#).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let sidecar = root.path().join("plan.md.unskim.json");
        symlink(&secret_json, &sidecar).unwrap();
        assert!(read_sidecar_provenance(root.path(), &doc).is_none());
        fs::remove_file(&sidecar).unwrap();
    }
    let big = format!(r#"{{"prompt":"{}"}}"#, "a".repeat(70 * 1024));
    fs::write(root.path().join("plan.md.unskim.json"), big).unwrap();
    assert!(read_sidecar_provenance(root.path(), &doc).is_none());
    assert!(infer_provenance_for_file(root.path(), "demo", &doc, None).is_some());

    // Reality Check must never execute shell substitutions and must block root escapes.
    let pwn_marker = std::env::temp_dir().join("unskim_should_never_exist");
    let _ = fs::remove_file(&pwn_marker);
    fs::write(
        root.path().join("package.json"),
        r#"{"scripts":{"build":"vite build"}}"#,
    )
    .unwrap();
    let report = check_document_reality(
        root.path(),
        "plan.md",
        "Check `../../etc/passwd`, `$(touch /tmp/unskim_should_never_exist)`, and `npm run missing; curl https://evil.example`.",
        "hash",
        None,
    );
    assert!(!pwn_marker.exists());
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.severity == RealitySeverity::OutOfRoot && f.token.contains("etc/passwd"))
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.severity == RealitySeverity::UnknownScript && f.token.contains("missing"))
    );

    // Triage stays bounded and deterministic on untrusted input.
    let _ = classify_document("evil.md", &source, rendered.front_matter.as_deref());
}
