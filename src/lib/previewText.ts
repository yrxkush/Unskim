import type { DocumentPaneState } from "$lib/types";

const MAX_PREVIEW_CHARS = 280;

function decodeEntities(raw: string): string {
  return raw
    .replace(/&nbsp;/gi, " ")
    .replace(/&amp;/gi, "&")
    .replace(/&lt;/gi, "<")
    .replace(/&gt;/gi, ">")
    .replace(/&quot;/gi, '"')
    .replace(/&#39;|&apos;/gi, "'");
}

/** Lightweight plain-text snippet extracted once without mounting Markdown, Mermaid, or CodeMirror. */
export function extractPlainPreview(
  pane: DocumentPaneState,
  maxChars = MAX_PREVIEW_CHARS,
): string {
  let raw = "";
  if (pane.editMode && pane.editorCurrentText) {
    raw = pane.editorCurrentText;
  } else if (pane.editorSource?.content && pane.editorDirty) {
    raw = pane.editorSource.content;
  } else if (pane.document?.mode === "plainText") {
    raw = pane.document.plainText;
  } else if (pane.document?.html) {
    raw = decodeEntities(
      pane.document.html
        .slice(0, 4096)
        .replace(/<(script|style)[^>]*>[\s\S]*?<\/\1>/gi, " ")
        .replace(/<\/(h[1-6]|p|li|tr|div|blockquote|pre)>/gi, " ")
        .replace(/<[^>]+>/g, " "),
    );
  }
  const collapsed = raw.replace(/\s+/g, " ").trim();
  if (!collapsed) return pane.loading ? "Loading…" : "Empty document";
  if (collapsed.length <= maxChars) return collapsed;
  return `${collapsed.slice(0, maxChars).trimEnd()}…`;
}

export function extractPlainLines(
  pane: DocumentPaneState,
  maxLines = 5,
): string[] {
  const preview = extractPlainPreview(pane, 640);
  if (!preview || preview === "Empty document" || preview === "Loading…") {
    return preview ? [preview] : [];
  }
  const words = preview.split(/\s+/);
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    if (lines.length >= maxLines) break;
    if (!line) {
      line = word;
    } else if (line.length + 1 + word.length <= 44) {
      line = `${line} ${word}`;
    } else {
      lines.push(line);
      line = word;
    }
  }
  if (line && lines.length < maxLines) lines.push(line);
  return lines;
}

/** Extracts up to 8 plain-text lines (preserving original line breaks where present). */
export function extractFirstEightLines(pane: DocumentPaneState): string[] {
  let raw = "";
  if (pane.editMode && pane.editorCurrentText) {
    raw = pane.editorCurrentText;
  } else if (pane.editorSource?.content && pane.editorDirty) {
    raw = pane.editorSource.content;
  } else if (pane.document?.mode === "plainText") {
    raw = pane.document.plainText;
  } else if (pane.document?.html) {
    raw = decodeEntities(
      pane.document.html
        .slice(0, 6144)
        .replace(/<(script|style)[^>]*>[\s\S]*?<\/\1>/gi, "")
        .replace(/<\/(h[1-6]|p|li|tr|div|blockquote|pre)>/gi, "\n")
        .replace(/<br\s*\/?>/gi, "\n")
        .replace(/<[^>]+>/g, ""),
    );
  }
  const lines = raw
    .split(/\r?\n/)
    .map((line) => line.replace(/\s+/g, " ").trim())
    .filter((line) => line.length > 0)
    .slice(0, 8);
  if (lines.length > 0) return lines;
  return [pane.loading ? "Loading…" : "Empty document"];
}

export function paneFolderLabel(pane: DocumentPaneState): string {
  const parts = pane.relPath.split(/[\\/]/).filter(Boolean);
  if (parts.length >= 2) {
    return pane.projectName
      ? `${pane.projectName} / ${parts[parts.length - 2]}`
      : parts[parts.length - 2];
  }
  return pane.projectName || "File";
}
