# Unskim

A quiet macOS and Windows desktop inbox for Markdown files written by coding agents.

Pick your project folders once. Files stay right where they are — Unskim never writes, moves, or deletes anything inside a watched folder unless you explicitly press Save or confirm Restore — and new or changed Markdown shows up in one keyboard-driven inbox with exact diffs since your last read.

![Unskim split view in the Nord theme with three Markdown files open side by side](assets/split-view-nord.webp)

## Screenshots

| Paper theme — 3 files open side by side | Side-by-side version compare |
| --- | --- |
| ![Unskim split view in the Paper light theme](assets/split-view-paper.webp) | ![Unskim comparing multiple versions side by side](assets/compare-versions.webp) |

## Download

Direct installer downloads — no `.zip` files and no GitHub sign-in required:

| Platform | Direct Download (`v0.5.0`) | Release Page |
|---|---|---|
| **macOS** (Apple Silicon, `.dmg`) | [Download `Unskim-macOS.dmg`](https://github.com/yrxkush/Unskim/releases/download/latest-macos/Unskim-macOS.dmg) | [`latest-macos`](https://github.com/yrxkush/Unskim/releases/tag/latest-macos) |
| **Windows** (x64, `.exe` setup wizard) | [Download `Unskim-Setup.exe`](https://github.com/yrxkush/Unskim/releases/download/latest-windows/Unskim-Setup.exe) | [`latest-windows`](https://github.com/yrxkush/Unskim/releases/tag/latest-windows) |

Both installers bundle the `unskim` CLI automatically and update on every push to `main`.

## Install

### macOS
1. Download [**`Unskim-macOS.dmg`**](https://github.com/yrxkush/Unskim/releases/download/latest-macos/Unskim-macOS.dmg).
2. Open the `.dmg` and drag **Unskim.app** into **Applications**.
3. Because the build is currently unsigned/ad-hoc signed, macOS Gatekeeper may ask you to allow it in **System Settings → Privacy & Security** (or right-click → **Open**).
4. Optional quick open from terminal:
   ```bash
   open -b dev.yrxkush.reader path/to/file.md
   ```

> **Note:** Translucent sidebar support uses Tauri's `macos-private-api` window transparency feature, intended for direct `.dmg` distribution rather than the Mac App Store.

### Windows
1. Download [**`Unskim-Setup.exe`**](https://github.com/yrxkush/Unskim/releases/download/latest-windows/Unskim-Setup.exe).
2. Double-click **`Unskim-Setup.exe`** to open the Unskim setup wizard (accept the MIT license, install per-user with no admin rights required, and launch — WebView2 installs automatically if missing).
3. Because the build is currently unsigned, Windows SmartScreen may show **"Windows protected your PC"** — click **More info** → **Run anyway**.

> **Current Windows status:** The app, branded NSIS setup wizard, right-side window controls, and `unskim.exe` binary are built and published directly in CI. The Named Pipe IPC server (for live `unskim` review callbacks) and silent `CoreWebView2.PrintToPdf` export are not implemented yet (PDF export falls back to print / Save as PDF).

## Quick walkthrough

1. Create a folder (e.g. `mkdir -p ~/unskim-demo`) and click **Add a folder** in Unskim.
2. Write a Markdown file:
   ```bash
   printf '%s\n' '# Plan: add login' '- add a users table' > ~/unskim-demo/plan.md
   ```
   It appears unread in your Inbox. Open and read it (Unskim saves a snapshot).
3. Change it:
   ```bash
   printf '%s\n' '- also drop the old users table' >> ~/unskim-demo/plan.md
   ```
   It reappears as changed (`+1`). Open it to see the exact diff (`d`), jump between changes (`n`/`p`), select lines and press `c` to comment, then click **Copy for agent**.

## Features

- **Unread & changed inbox** across multiple watched folders (including bulk subfolder import queue; dotfiles/gitignored notes such as `.claude/plans` are opt-in; skips `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, and `vendor`). First scan marks existing files read.
- **Line & section diffs + per-hunk revert** against the version you last read (`+`/`-` markers, `d` toggle, `n`/`p` hunk jumps, per-row counts).
- **Split view (up to 15 panes), Task View & multi-select** with horizontal tiling, edge resizing, **Same width**, bottom pane navigator, drag-to-open, and hold-sweep selection.
- **Built-in editor & version history** with CodeMirror 6 (optional Vim mode), explicit-only atomic saves (symlink rejection, BLAKE3 expected-hash check, backup before overwrite, line-ending/permission preservation), and side-by-side **Compare**.
- **Provenance, offline Reality Check, triage & version stacking** — shows agent/repo/session metadata, verifies cited paths/line numbers/scripts offline without running shell commands, classifies `Decision` vs `FYI`, supports tags/pin/archive, and stacks versioned docs.
- **Review comments & Copy for agent** stored locally in SQLite (auto-re-anchored on edits; missing quotes marked `Outdated`).
- **`unskim` CLI & local IPC loop** — `open`, `open-dir`, `review`, `inbox`, `check`, `check-dir`, and agent hooks (`claude-post-tool`, `claude-stop`, `codex-notify`, `cursor`) over a local permission-restricted Unix socket with zero TCP ports.
- **Full-text search & safe rendering** — `Cmd+K` / `Ctrl+K` (SQLite FTS5), `Cmd+F` / `Ctrl+F`, GFM tables, task lists, syntax highlighting, KaTeX math, lazy Mermaid diagrams (`securityLevel: "strict"`), and confined local raster images.
- **Customization** — 11 themes (System, Light, Paper, Solarized, Sage, Sepia, Dark, Nord, Dracula, Gruvbox, High Contrast), Solid or Translucent surfaces, Serif/Sans, `13–50px` text size with trackpad pinch-to-zoom, and 60 Hz default / 120 Hz cap.

## Keyboard shortcuts

| Key (macOS / Windows) | Action |
| --- | --- |
| `j` / `k` | Move down / up in file list |
| `Enter` | Open selected file |
| `u` | Mark current file unread |
| `d` | Toggle rendered view / diff view |
| `n` / `p` | Jump to next / previous change hunk |
| `c` | Comment on selected lines or text |
| `Shift+C` | Toggle comments panel |
| `e` | Open current file in configured editor |
| `Cmd+K` / `Ctrl+K` | Open search & command palette |
| `Cmd+F` / `Ctrl+F` | Find in document |
| `Cmd+O` / `Ctrl+O` | Open a standalone Markdown file |
| `Cmd+R` / `Ctrl+R` | Reload current file |
| `Cmd+\` / `Ctrl+\` | Toggle sidebar |
| `Cmd+Shift+O` / `Ctrl+Shift+O` | Toggle Task View grid |
| `Cmd+,` / `Ctrl+,` | Open Settings |
| `Cmd+=` / `Cmd+-` / `Cmd+0` (`Ctrl`) | Increase / decrease / reset text size |
| `Esc` | Close modal, palette, find bar, or popover |

## Security & privacy

- **Local only:** no network calls, accounts, or telemetry.
- **Explicit-only writes:** watched folders are only written when you press Save or confirm Restore (atomic write, symlink/reparse rejection, BLAKE3 expected-hash check with no force bypass, and backup in local history when enabled). App data lives in `~/Library/Application Support/dev.yrxkush.reader/` (macOS) or the equivalent per-user app data directory (Windows).
- **Untrusted Markdown:** parsed with `comrak` (`unsafe = false`) and sanitized with `ammonia` strict allowlists; remote images are blocked; local raster images are canonicalized and confined to the project root (SVGs rejected); Mermaid runs in `securityLevel: "strict"`; external links require confirmation and allow only `http`, `https`, and `mailto`.
- **Strict CSP & IPC:** release CSP blocks inline/remote scripts; UI has no `fs` or `shell` plugin access and passes opaque IDs rather than filesystem paths.

## Development

Requires Xcode Command Line Tools (macOS) or MSVC build tools (Windows), Rust (`rustup`), and Node.js 22.12+. On macOS, run `bash doctor.sh` to check prerequisites.

```bash
npm install
npm run tauri dev
```

Verify checks before committing:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
```

Build release installer locally:

```bash
npm run tauri build
```

## License

[MIT](LICENSE) — Copyright (c) 2026 yrxkush.
