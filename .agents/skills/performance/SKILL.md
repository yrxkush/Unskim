---
name: performance
description: Performance rules for this app. Use when writing scanning, watching, indexing, database, rendering or build config code, or when anything feels slow.
---
# Targets (release build, measure and report real numbers)
Open a file while running: under 200 ms. Cold start: under 1 s. 5,000 files indexed with a responsive UI.

# Rules
- Measure first. No optimisation without a number.
- Scan and hash off the main thread.
- Debounce watcher events by 300 ms per path.
- Re-hash only when size or modified time changed.
- SQLite in WAL mode, bulk inserts in one transaction.
- Virtualise lists over 200 rows.
- Load Mermaid and the code highlighter only when a document needs them.
- Files over 2 MB open as plain text.

# Release profile (Cargo workspace root)
```toml
[profile.release]
codegen-units = 1
lto = true
opt-level = "s"
panic = "abort"
strip = true
```
