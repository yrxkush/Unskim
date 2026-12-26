# Project

Unskim is a macOS desktop inbox for Markdown files written by coding agents.

## Name
- The app name is `Unskim` and lives in `productName`, window titles, and user-facing docs.
- Bundle identifier is `dev.yrxkush.reader` and never changes, because app data is stored under it.
- Keep code, crates, file names, database tables, and CSS classes free of brand names.

## Stack
Tauri 2, Rust core in `crates/core` (no Tauri imports), Svelte 5 + TypeScript UI.

## Hard rules
- Never write, move, or delete inside a watched folder unless the user explicitly presses Save or confirms Restore. Never write otherwise.
- Atomic saves must verify symlink containment, check loaded content hash against disk before writing (no force bypass), preserve line endings/final newline/permissions, and ignore only `.md-edit-tmp-*` temp files in watchers.
- No network calls, accounts or telemetry in the app.
- Markdown files are untrusted input.
- Every action works from the keyboard.
- macOS first. No Windows code yet, but don't hardcode `/` path joins.

## How to work
- Never overwrite `AGENTS.md`, `.agents/` or `doctor.sh`.
- Ask before installing anything. Check whether it exists first.
- Your training data may be old. Check current docs at v2.tauri.app and svelte.dev.
- Say why before adding a dependency.
- Never run destructive commands (`rm -rf`, `git reset --hard`, force push) without asking.
- Never say done without running the `verify` skill and showing the output.
