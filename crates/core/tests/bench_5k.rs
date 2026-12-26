use std::fs;
use std::time::Instant;

use md_core::{Database, scan_project};
use tempfile::TempDir;

#[test]
#[ignore = "generates 5,000 files; run manually with --ignored --nocapture"]
fn benchmark_index_5000_markdown_files() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    for bucket in 0..50 {
        let sub = root.join(format!("project-{bucket:02}"));
        fs::create_dir_all(&sub).unwrap();
        for idx in 0..100 {
            let file = sub.join(format!("note-{idx:03}.md"));
            fs::write(
                file,
                format!("# Note {bucket}-{idx}\n\nSample agent summary paragraph for indexing.\n"),
            )
            .unwrap();
        }
    }

    let db_path = dir.path().join(".index.db");
    let mut db = Database::open(&db_path).unwrap();
    let (project, _) = db.add_or_get_project(root).unwrap();

    let t0 = Instant::now();
    let stats1 = scan_project(&mut db, project.id).unwrap();
    let initial_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let stats2 = scan_project(&mut db, project.id).unwrap();
    let warm_ms = t1.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(stats1.total_seen, 5000);
    assert_eq!(stats1.added, 5000);
    assert!(db.list_inbox().unwrap().is_empty());
    assert_eq!(stats2.updated, 0);
    assert_eq!(stats2.added, 0);

    println!("5,000 files initial scan (walk + hash + 1 SQLite tx): {initial_ms:.1} ms");
    println!("5,000 files warm rescan (0 changes, skip re-hash):   {warm_ms:.1} ms");
}
