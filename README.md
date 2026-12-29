# Unskim

A quiet macOS and Windows desktop inbox for Markdown files written by coding agents.

Pick your project folders once. Files stay right where they are — Unskim never writes, moves, or deletes anything inside a watched folder unless you explicitly press Save or confirm Restore — and new or changed Markdown shows up in one keyboard-driven inbox with line-by-line diffs since your last read.

## Demo

<!-- Attach a 20-second screen recording or GIF here before publishing a release. -->

Quick 2-minute walkthrough:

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
   It reappears as changed (`1 new line`). Open it to see the exact `+` line highlighted, press `n`/`p` to jump between changes, select lines and press `c` to comment, then click **Copy for agent**.

## Features

- **Unread & changed inbox** across multiple watched folders (includes dotfiles and gitignored notes such as `.claude/plans` opt-in; skips `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, `vendor`). First scan marks existing files read.
- **What changed diff** against the version you last read (`+` and `-` markers, `d` toggle, `n`/`p` hunk jumps, per-row change counts).
- **Review comments & Copy for agent** stored locally in SQLite (auto-re-anchored on edits; missing quotes marked `Outdated`).
- **Full-text search & command palette** (`Cmd+K`, SQLite FTS5) plus in-document find (`Cmd+F`).
- **Quiet 3-column reader** (GFM tables, task lists, code highlighting, lazy-loaded Mermaid diagrams, System/Light/Dark themes, Serif/Sans, adjustable text size and line width, optional translucent native macOS sidebar).
- **Open from anywhere** via Finder double-click, drag and drop, or `open -b dev.yrxkush.reader README.md`.
- **Daily driver** Dock unread badge, mark all read, remembered window size and last opened file.

## Keyboard shortcuts

| Key                         | Action                                     |
| --------------------------- | ------------------------------------------ |
| `j` / `k`                   | Move down / up in file list                |
| `Enter`                     | Open selected file                         |
| `u`                         | Mark current file unread                   |
| `d`                         | Toggle rendered view / diff view           |
| `n` / `p`                   | Jump to next / previous change hunk        |
| `c`                         | Comment on selected lines or text          |
| `Shift+C`                   | Toggle comments panel                      |
| `e`                         | Open current file in configured editor     |
| `Cmd+K`                     | Open search & command palette              |
| `Cmd+F`                     | Find in document                           |
| `Cmd+O`                     | Open a standalone Markdown file            |
| `Cmd+R`                     | Reload current file                        |
| `Cmd+\`                     | Toggle sidebar                             |
| `Cmd+,`                     | Open Settings                              |
| `Cmd+=` / `Cmd+-` / `Cmd+0` | Increase / decrease / reset text size      |
| `Esc`                       | Close modal, palette, find bar, or popover |

## Download

Automated builds are published as GitHub Actions artifacts on every push to `main`:

| Platform | Latest build (`v0.5.0`) | All builds | Artifact |
|---|---|---|---|
| **Windows** (`*-setup.exe` + `unskim.exe`) | [Download Windows `.exe`](https://github.com/yrxkush/Unskim/actions/runs/52474564837) | [Windows Build workflow](https://github.com/yrxkush/Unskim/actions/workflows/windows-build.yml) | `Unskim-Windows-Setup-exe` |
| **macOS** (`.dmg` + `unskim`) | [Download macOS `.dmg`](https://github.com/yrxkush/Unskim/actions/runs/52474564835) | [macOS Build workflow](https://github.com/yrxkush/Unskim/actions/workflows/macos-build.yml) | `Unskim-macOS-Installer` |

> **Note:** GitHub Actions artifacts require signing in to GitHub to download. Scroll to the **Artifacts** section at the bottom of the run page and unzip the downloaded file, or use the GitHub CLI:
> ```bash
> gh run download 52474564837 -n Unskim-Windows-Setup-exe -D ~/Downloads/unskim-win
> gh run download 52474564835 -n Unskim-macOS-Installer -D ~/Downloads/unskim-mac
> ```

## Install (macOS)

1. Download **`Unskim-macOS-Installer`** from the [latest macOS build](https://github.com/yrxkush/Unskim/actions/runs/52474564835) (or build locally with `npm run tauri build`) and unzip the `.dmg`.
2. Drag **Unskim.app** into **Applications**.
3. If the build is unsigned, macOS Gatekeeper may ask you to allow it in **System Settings → Privacy & Security** (or right-click → **Open**).
4. Optional quick open from terminal:
   ```bash
   open -b dev.yrxkush.reader path/to/file.md
   ```

> **Note:** Translucent sidebar support enables Tauri's `macos-private-api` window transparency feature, which is intended for direct DMG/Homebrew distribution rather than the Mac App Store.

## Install (Windows)

1. Download **`Unskim-Windows-Setup-exe`** from the [latest Windows build](https://github.com/yrxkush/Unskim/actions/runs/52474564837) and unzip it.
2. Double-click the `*-setup.exe` installer (installs per-user with no admin rights required and automatically downloads WebView2 if missing).
3. Because the installer is currently unsigned, Windows SmartScreen may show **"Windows protected your PC"** — click **More info** → **Run anyway**.

> **Current Windows status:** The app, NSIS installer, right-side window controls, and `unskim.exe` binary are built in CI. The Named Pipe IPC server (for live `unskim` review callbacks) and silent `CoreWebView2.PrintToPdf` export are not implemented yet (PDF export falls back to print / Save as PDF).

## Security & privacy

- **Local only:** no network calls, accounts, or telemetry.
- **Explicit-only writes:** watched folders are only written when you press Save or confirm Restore (atomic write, symlink rejection, hash conflict check, and backup in local history when enabled); metadata, snapshots, version history, comments, and the FTS5 index live in `~/Library/Application Support/dev.yrxkush.reader/`.
- **Untrusted Markdown:** parsed with `comrak` (`unsafe = false`) and sanitized with `ammonia` strict allowlists; remote images are blocked; local raster images are canonicalized and confined to the project root (symlinks included, SVGs rejected); Mermaid runs in `securityLevel: "strict"`; external links require confirmation and allow only `http`, `https`, and `mailto`.
- **Strict CSP & IPC:** release CSP blocks inline/remote scripts; UI has no `fs` or `shell` plugin access and passes opaque IDs rather than filesystem paths.

## Development

Requires macOS with Xcode Command Line Tools, Rust (`rustup`), and Node.js 22.12+. Run `bash doctor.sh` to check prerequisites.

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

Build release `.app` and `.dmg`:

```bash
npm run tauri build
```

## License

[MIT](LICENSE)
