---
name: ui
description: UI and UX rules for this app. Use for any screen, component, style, shortcut, empty state or error message.
---
# Direction
Apple Mail's structure, iA Writer's calm. The document is the loudest thing on screen. No floating toolbar capsules, no pill buttons, no gradients, no glows, no rounded outer window frames, and no translucency behind the file list or document.

# Layout
Three edge-to-edge columns separated by single 1px lines (no gaps, no outer padding):
- Sidebar: 200px default (160 to 280px). Below 900px wide, hide the sidebar.
- File list: 280px default (240 to 400px).
- Reader: takes the remaining width, document centered at max 72ch (configurable).
- All three top rows are 52px tall and line up.

# Traffic lights (macOS overlay)
- `titleBarStyle: "Overlay"`, `hiddenTitle: true`, `trafficLightPosition: { x: 16, y: 20 }`.
- Keep the left 80px of the top row clear; put the sidebar toggle at the right end of the sidebar header.
- When the sidebar is hidden, give the list top row `padding-left: 84px`.
- Empty top-row space drags the window (`data-tauri-drag-region`).

# Shape and spacing
- Radius: 6px rows, buttons, and segmented controls; 8px menus/popovers; 10px Settings sheet. Nothing fully round except the 6px unread dot (`border-radius: 50%`). Never use `999px` or `rounded-full`.
- Spacing scale: 4, 8, 12, 16, 24, 32px only.
- Sidebar row 28px, file row 52px, icon button 28px square.

# Tokens (define as CSS variables, support System / Light / Dark)
| Token | Light | Dark |
|---|---|---|
| reader | #FFFFFF | #1E1E20 |
| list | #FAFAFA | #232326 |
| sidebar | #F2F2F3 | #28282B |
| line | #E3E3E5 | #38383C |
| selected | #E6E6E9 | #3A3A40 |
| text | #1D1D1F | #ECECEE |
| muted | #5F5F66 | #A8A8B0 |
| accent | #0A5FD1 | #7AB0FF |

Accent is only for the unread dot, links, and focus ring.

# Type
- Interface: `-apple-system`, 13px. Section labels: 11px muted.
- Document: `Charter, ui-serif, Georgia` (or Sans option), 17px default (adjustable 13 to 24px), line height 1.6.
- Code: `ui-monospace, Menlo`.

# Icons
- `@lucide/svelte` only, imported singly (`import Inbox from '@lucide/svelte/icons/inbox'`). No emoji, text glyphs, or hand-drawn SVG.
- 16px, `strokeWidth={1.75}`, `currentColor`, round caps and joins.
- Every icon button has an `aria-label` and tooltip.

# Rows, toolbar, and settings
- File row: filename (or `folder / file` for `SKILL.md`, `README.md`, `index.md`), parent folder below (muted), relative time on the right. Unread uses a 6px dot and bold name. One selection style; keyboard focus follows it.
- Reader top row: filename and path as plain text; right side has mark unread (`mail`), open in editor (`square-pen`), and text size (`a-large-small`).
- Settings (`Cmd+,`): Appearance (Theme: System/Light/Dark; Sidebar: Solid default/Translucent 55% alpha over native macOS `sidebar` vibrancy), Reading (Font: Serif/Sans, text size, line width), Folders (add/remove/mute), Editor. Changes apply immediately and persist.

# Keys
j/k move, Enter open, u mark unread, e open in editor, Cmd+, settings, Cmd+\ toggle sidebar, Cmd+O open file, Cmd+R reload, Cmd+= / Cmd+- / Cmd+0 text size, Esc close. Single-letter keys are ignored while typing in a field.

# States
- First run (no folders): "See what your agents wrote" / "Add a project folder. New and changed Markdown lands in your Inbox." and one button ("Add a folder").
- Empty inbox: "Nothing new".
- Errors: what failed and what to do next. No apologies.

# Quality floor
Visible focus ring. Respect reduced motion.

# Before calling UI work done
Screenshot light, dark, translucent sidebar, 900px wide, and sidebar hidden. Confirm nothing sits under the traffic lights. Confirm `grep -rnE "999+px|rounded-full" src` finds nothing. Do one keyboard-only pass.
