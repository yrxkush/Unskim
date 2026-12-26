use std::fs;
use std::path::PathBuf;

use md_core::{FileRegistry, RenderMode, render_markdown};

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

    // Mermaid block stays escaped inert code text before Mermaid strict rendering.
    assert!(rendered.has_mermaid);
    assert!(rendered.html.contains("class=\"language-mermaid\""));
    assert!(rendered.html.contains("&lt;img src=x onerror=alert(1)&gt;"));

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
        "etc/passwd",
        "vector.svg",
    ] {
        assert!(
            !lower.contains(forbidden),
            "forbidden output {forbidden:?} found in rendered evil.md:\n{}",
            rendered.html
        );
    }

    // Outside the escaped Mermaid code block, no inline event handler strings remain at all.
    let mermaid_start = rendered
        .html
        .find("<pre><code class=\"language-mermaid\">")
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

    // Remote images must be blocked and counted (Markdown remote image).
    assert_eq!(rendered.blocked_remote_images, 1);
    assert!(rendered.html.contains("[remote image blocked: remote]"));

    // Traversal, absolute, SVG, and javascript: images must never register as local images.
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
