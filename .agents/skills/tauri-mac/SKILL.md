---
name: tauri-mac
description: Tauri 2 and macOS specifics for this app. Use for app setup, file opening, file associations, watching, scanning or bundling.
---
# Opening files
- Declare in `tauri.conf.json` under `bundle`:
```json
"fileAssociations": [{ "ext": ["md", "markdown", "mdx"], "name": "Markdown", "role": "Viewer" }]
```
- macOS delivers files through `RunEvent::Opened`. On cold start it can fire before the UI is ready, so store the paths in state and let the UI fetch them.
- Associations only work on the built app in /Applications, not in `tauri dev`.

# Scanning
- With the `ignore` crate turn off hidden-file and gitignore filtering. Agent notes often live in ignored folders.
- Always skip node_modules, .git, target, dist, build, .venv, vendor.
- Editors save by rename. Watch folders, not single files.
- First scan marks everything read.
