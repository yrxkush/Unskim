---
name: ui
description: UI and UX rules for this app. Use for any screen, component, style, shortcut, empty state or error message.
---
# Direction
A reading tool. The document is the loudest thing on screen. Chrome stays quiet. No gradients, no card grids, no decorative animation.

# Tokens (define as CSS variables, follow system light/dark)
| Token | Light | Dark |
|---|---|---|
| bg | #FFFFFF | #1B1D21 |
| sidebar | #F3F4F6 | #23262B |
| text | #1C1E21 | #E6E7E9 |
| muted | #5F6670 | #A0A6AF |
| accent | #2456C8 | #8AB0FF |
| added | #E3F4E5 | #1F3A27 |
| removed | #FBE5E5 | #44262A |

# Type
- Interface: `-apple-system`, 13px.
- Document: `Charter, ui-serif, Georgia`, 17px default, adjustable 13 to 24px, line height 1.6, max width 72ch.
- Code: `ui-monospace, Menlo`.

# Layout
Sidebar (inbox, then projects) plus reader. Sidebar resizes from 200 to 420px and remembers its width.

# Keys
j/k move, Enter open, u mark unread, e open in editor, Cmd+K palette, Cmd+F find, Cmd+= / Cmd+- / Cmd+0 text size, Esc close.
Single-letter keys are ignored while typing in a field.

# States
- No folders: one button, "Add a folder".
- Empty inbox: "Nothing new" and the palette shortcut.
- Errors: what failed and what to do next. No apologies.

# Quality floor
Visible focus ring. Never colour alone (unread has a dot, diffs have + and -). Respect reduced motion.

# Before calling UI work done
Screenshot light, dark and a 700px wide window. Do one keyboard-only pass. List what looks wrong, then fix it.
