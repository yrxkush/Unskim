---
name: security
description: Security rules for this app. Use when touching rendering, HTML, links, images, file paths, Tauri commands, capabilities, IPC or dependencies.
---
# Threat
A downloaded or agent-written .md file tries to run script, read other files or phone home.

# Rules
- Render with comrak, then clean with ammonia. Nothing reaches the DOM unsanitised.
- Mermaid `securityLevel: "strict"`.
- Release CSP: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost`
- If the dev server needs more, set `devCsp`. Never loosen the release policy.
- Don't give the UI the fs or shell plugins. Commands take a file ID, not a path.
- Never write inside a watched folder except on explicit user Save or confirmed Restore. Atomic saves must reject symlinks, verify loaded `expected_hash` against disk (no force bypass), preserve line endings/final newline/permissions, back up disk bytes to history before overwriting, and ignore only `.md-edit-tmp-*` temp files in watchers.
- Canonicalise paths. Local images load only from inside the project root, symlinks included.
- Only http, https and mailto links open, outside the app, after showing the full URL.
- Any socket lives in the app data folder with mode 0600.

# Test file
Keep `fixtures/evil.md` with a script tag, an img onerror, a javascript: link, an iframe, an SVG with onload, a remote image and an image path using `../../`. A test must prove each one is harmless.

# Before release
Run `cargo audit` (ask before installing it) and `npm audit`. Report findings; don't force-upgrade blindly.
