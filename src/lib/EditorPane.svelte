<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { Compartment, EditorState, StateEffect, StateField, Transaction } from "@codemirror/state";
  import {
    Decoration,
    EditorView,
    drawSelection,
    highlightActiveLine,
    keymap,
    lineNumbers,
    type DecorationSet,
  } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
  import { HighlightStyle, indentUnit, syntaxHighlighting } from "@codemirror/language";
  import { markdown } from "@codemirror/lang-markdown";
  import { tags } from "@lezer/highlight";
  import Columns2 from "@lucide/svelte/icons/columns-2";
  import Lock from "@lucide/svelte/icons/lock";
  import Save from "@lucide/svelte/icons/save";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import type { EditableSource, RenderedDocument } from "./types";

  interface Props {
    fileName: string;
    source: EditableSource;
    saving: boolean;
    historyBackupAvailable: boolean;
    translucent?: boolean;
    fontSize?: number;
    vimMode?: boolean;
    tabSize?: 2 | 4;
    wordWrap?: boolean;
    conflict: { diskHash: string; diskContent: string | null } | null;
    saveError: string | null;
    previewDoc: RenderedDocument | null;
    showPreview: boolean;
    initialJumpLine?: number | null;
    onJumpLineConsumed?: () => void;
    onDirtyChange: (dirty: boolean) => void;
    onContentChange: (content: string) => void;
    onSave: (content: string, expectedHash: string) => void;
    onTakeTheirs: () => void;
    onCompareConflict: () => void;
    onTogglePreview: () => void;
    onClose: () => void;
  }

  let {
    fileName,
    source,
    saving,
    historyBackupAvailable,
    translucent = false,
    fontSize = 17,
    vimMode = false,
    tabSize = 2,
    wordWrap = true,
    conflict,
    saveError,
    previewDoc,
    showPreview,
    initialJumpLine = null,
    onJumpLineConsumed,
    onDirtyChange,
    onContentChange,
    onSave,
    onTakeTheirs,
    onCompareConflict,
    onTogglePreview,
    onClose,
  }: Props = $props();

  let editorHost = $state<HTMLDivElement | null>(null);
  let loadedText = $state("");
  let currentText = $state("");
  let confirmingNoBackup = $state(false);
  let keepMineButton = $state<HTMLButtonElement | null>(null);
  let cancelConfirmButton = $state<HTMLButtonElement | null>(null);

  let dirty = $derived(currentText !== loadedText);

  let view: EditorView | null = null;
  const readOnlyCompartment = new Compartment();
  const fontSizeCompartment = new Compartment();
  const vimCompartment = new Compartment();
  const wrapCompartment = new Compartment();
  const tabCompartment = new Compartment();
  let lastAppliedVim = false;
  let lastAppliedWrap = true;
  let lastAppliedTabSize: 2 | 4 = 2;
  let vimLoadToken = 0;
  let applyingExternalReset = false;
  let lastSourceKey = "";
  let lastReadOnly: boolean | null = null;
  let lastAppliedFontSize = 17;
  let fontScrollRafId: number | null = null;
  let lastReportedDirty = false;
  let lastConflictHash: string | null = null;
  let jumpHighlightTimeoutId: ReturnType<typeof setTimeout> | null = null;
  let lastConsumedJumpLine: number | null = null;

  const setJumpHighlight = StateEffect.define<number | null>();

  const jumpHighlightField = StateField.define<DecorationSet>({
    create() {
      return Decoration.none;
    },
    update(decorations, tr) {
      let next = decorations.map(tr.changes);
      for (const effect of tr.effects) {
        if (effect.is(setJumpHighlight)) {
          const lineNumber = effect.value;
          if (lineNumber === null || tr.state.doc.lines === 0) {
            next = Decoration.none;
          } else {
            const clamped = Math.min(Math.max(1, Math.trunc(lineNumber)), tr.state.doc.lines);
            const line = tr.state.doc.line(clamped);
            next = Decoration.set([
              Decoration.line({ class: "cm-jump-highlight" }).range(line.from),
            ]);
          }
        }
      }
      return next;
    },
    provide: (field) => EditorView.decorations.from(field),
  });

  export function jumpToLine(line: number): void {
    if (!view || !Number.isFinite(line) || view.state.doc.lines === 0) return;
    const clamped = Math.min(Math.max(1, Math.trunc(line)), view.state.doc.lines);
    const pos = view.state.doc.line(clamped).from;
    if (jumpHighlightTimeoutId !== null) {
      clearTimeout(jumpHighlightTimeoutId);
      jumpHighlightTimeoutId = null;
    }
    view.dispatch({
      selection: { anchor: pos },
      effects: [
        EditorView.scrollIntoView(pos, { y: "center" }),
        setJumpHighlight.of(clamped),
      ],
    });
    view.focus();
    jumpHighlightTimeoutId = setTimeout(() => {
      jumpHighlightTimeoutId = null;
      if (!view) return;
      view.dispatch({ effects: setJumpHighlight.of(null) });
    }, 650);
  }

  function fontSizeTheme(size: number) {
    const clamped = Math.min(24, Math.max(13, Math.round(size)));
    const gutterSize = Math.max(11, Math.round(clamped * 0.78));
    return EditorView.theme({
      "&": {
        fontSize: `${clamped}px`,
      },
      ".cm-gutters": {
        fontSize: `${gutterSize}px`,
      },
    });
  }

  const calmTheme = EditorView.theme({
    "&": {
      height: "100%",
      backgroundColor: "var(--reader)",
      color: "var(--text)",
      fontFamily: "var(--mono-font)",
    },
    "&.cm-focused": {
      outline: "none",
    },
    ".cm-scroller": {
      fontFamily: "var(--mono-font)",
      lineHeight: "1.6",
      overflow: "auto",
    },
    ".cm-content": {
      padding: "24px 24px 64px",
      maxWidth: "72ch",
      caretColor: "var(--accent)",
    },
    ".cm-line": {
      padding: "0",
    },
    ".cm-gutters": {
      backgroundColor: "var(--list)",
      color: "var(--muted)",
      borderRight: "1px solid var(--line)",
      fontFamily: "var(--mono-font)",
    },
    ".cm-lineNumbers .cm-gutterElement": {
      padding: "0 8px 0 12px",
      minWidth: "40px",
    },
    ".cm-activeLine": {
      backgroundColor: "color-mix(in srgb, var(--selected) 45%, transparent)",
    },
    ".cm-activeLineGutter": {
      backgroundColor: "var(--selected)",
      color: "var(--text)",
    },
    ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection": {
      backgroundColor: "color-mix(in srgb, var(--accent) 22%, transparent)",
    },
    ".cm-cursor, .cm-dropCursor": {
      borderLeftColor: "var(--accent)",
      borderLeftWidth: "2px",
    },
  });

  const markdownHighlight = HighlightStyle.define([
    { tag: tags.heading, fontWeight: "600", color: "var(--text)" },
    { tag: tags.strong, fontWeight: "600", color: "var(--text)" },
    { tag: tags.emphasis, fontStyle: "italic", color: "var(--text)" },
    { tag: tags.strikethrough, textDecoration: "line-through", color: "var(--muted)" },
    { tag: [tags.link, tags.url], color: "var(--accent)", textDecoration: "underline" },
    { tag: tags.quote, color: "var(--muted)", fontStyle: "italic" },
    { tag: tags.monospace, fontFamily: "var(--mono-font)", color: "var(--text)" },
    {
      tag: [tags.meta, tags.processingInstruction, tags.punctuation, tags.comment],
      color: "var(--muted)",
    },
  ]);

  function sourceKey(name: string, src: EditableSource): string {
    return `${name}\0${src.hash}\0${src.content.length}\0${src.content}`;
  }

  function reportDirty(nextDirty: boolean): void {
    if (nextDirty !== lastReportedDirty) {
      lastReportedDirty = nextDirty;
      onDirtyChange(nextDirty);
    }
  }

  function readOnlyExtensions(readOnly: boolean) {
    return [EditorState.readOnly.of(readOnly), EditorView.editable.of(!readOnly)];
  }

  function triggerSave(): void {
    if (source.readOnly || saving || !dirty || conflict !== null) return;
    onSave(currentText, source.hash);
  }

  async function handleKeepMineClick(): Promise<void> {
    if (!conflict || saving || source.readOnly) return;
    if (!historyBackupAvailable) {
      confirmingNoBackup = true;
      await tick();
      if (confirmingNoBackup) {
        cancelConfirmButton?.focus();
      }
      return;
    }
    onSave(currentText, conflict.diskHash);
  }

  function confirmKeepMineWithoutBackup(): void {
    if (!conflict || saving || source.readOnly) return;
    confirmingNoBackup = false;
    onSave(currentText, conflict.diskHash);
  }

  function cancelKeepMineConfirm(): void {
    confirmingNoBackup = false;
    keepMineButton?.focus();
  }

  function handleDocumentKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && confirmingNoBackup) {
      event.preventDefault();
      event.stopPropagation();
      cancelKeepMineConfirm();
      return;
    }
    if (
      !event.defaultPrevented &&
      (event.metaKey || event.ctrlKey) &&
      !event.shiftKey &&
      !event.altKey &&
      event.key.toLowerCase() === "s"
    ) {
      event.preventDefault();
      event.stopPropagation();
      triggerSave();
    }
  }

  onMount(() => {
    if (!editorHost) return;

    const initialContent = source.content;
    loadedText = initialContent;
    currentText = initialContent;
    lastSourceKey = sourceKey(fileName, source);
    lastReadOnly = source.readOnly;
    lastAppliedFontSize = fontSize;
    lastAppliedWrap = wordWrap;
    lastAppliedTabSize = tabSize === 4 ? 4 : 2;
    reportDirty(false);

    const state = EditorState.create({
      doc: initialContent,
      extensions: [
        vimCompartment.of([]),
        lineNumbers(),
        drawSelection(),
        highlightActiveLine(),
        history(),
        markdown(),
        wrapCompartment.of(wordWrap ? EditorView.lineWrapping : []),
        tabCompartment.of([
          EditorState.tabSize.of(tabSize),
          indentUnit.of(" ".repeat(tabSize)),
        ]),
        jumpHighlightField,
        calmTheme,
        fontSizeCompartment.of(fontSizeTheme(fontSize)),
        syntaxHighlighting(markdownHighlight),
        readOnlyCompartment.of(readOnlyExtensions(source.readOnly)),
        keymap.of([
          {
            key: "Mod-s",
            preventDefault: true,
            run: () => {
              triggerSave();
              return true;
            },
          },
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged || applyingExternalReset) return;
          const next = update.state.doc.toString();
          currentText = next;
          onContentChange(next);
          reportDirty(next !== loadedText);
        }),
      ],
    });

    view = new EditorView({
      state,
      parent: editorHost,
    });

    if (initialJumpLine !== null) {
      lastConsumedJumpLine = initialJumpLine;
      const targetLine = initialJumpLine;
      untrack(() => {
        jumpToLine(targetLine);
        onJumpLineConsumed?.();
      });
    }

    document.addEventListener("keydown", handleDocumentKeydown, true);

    return () => {
      if (jumpHighlightTimeoutId !== null) {
        clearTimeout(jumpHighlightTimeoutId);
        jumpHighlightTimeoutId = null;
      }
      if (fontScrollRafId !== null) {
        cancelAnimationFrame(fontScrollRafId);
        fontScrollRafId = null;
      }
      document.removeEventListener("keydown", handleDocumentKeydown, true);
      view?.destroy();
      view = null;
    };
  });

  $effect(() => {
    const nextKey = sourceKey(fileName, source);
    const nextContent = source.content;
    const nextReadOnly = source.readOnly;

    if (!view) return;

    if (nextReadOnly !== lastReadOnly) {
      lastReadOnly = nextReadOnly;
      view.dispatch({
        effects: readOnlyCompartment.reconfigure(readOnlyExtensions(nextReadOnly)),
      });
    }

    if (nextKey !== lastSourceKey) {
      const sameDocText = view.state.doc.toString() === nextContent;
      lastSourceKey = nextKey;
      loadedText = nextContent;
      currentText = nextContent;
      if (!sameDocText) {
        applyingExternalReset = true;
        try {
          view.dispatch({
            changes: { from: 0, to: view.state.doc.length, insert: nextContent },
            selection: { anchor: 0 },
            annotations: Transaction.addToHistory.of(false),
          });
        } finally {
          applyingExternalReset = false;
        }
      }
      reportDirty(false);
    }
  });

  $effect(() => {
    const nextSize = fontSize;
    if (!view || nextSize === lastAppliedFontSize) return;
    const scroller = view.scrollDOM;
    const maxPrev = scroller.scrollHeight - scroller.clientHeight;
    const ratio = maxPrev > 0 ? scroller.scrollTop / maxPrev : 0;
    const prevTop = scroller.scrollTop;
    lastAppliedFontSize = nextSize;
    view.dispatch({
      effects: fontSizeCompartment.reconfigure(fontSizeTheme(nextSize)),
    });
    if (fontScrollRafId !== null) {
      cancelAnimationFrame(fontScrollRafId);
    }
    fontScrollRafId = requestAnimationFrame(() => {
      fontScrollRafId = null;
      if (!view) return;
      const s = view.scrollDOM;
      const maxNext = Math.max(0, s.scrollHeight - s.clientHeight);
      s.scrollTop = maxPrev > 0 ? Math.round(ratio * maxNext) : prevTop;
    });
  });

  $effect(() => {
    const enabled = vimMode;
    if (!view || enabled === lastAppliedVim) return;
    lastAppliedVim = enabled;
    const token = ++vimLoadToken;
    if (!enabled) {
      view.dispatch({ effects: vimCompartment.reconfigure([]) });
      return;
    }
    void import("@replit/codemirror-vim")
      .then(({ vim }) => {
        if (!view || token !== vimLoadToken || !vimMode) return;
        view.dispatch({ effects: vimCompartment.reconfigure(vim()) });
      })
      .catch(() => {});
  });

  $effect(() => {
    const nextWrap = wordWrap;
    if (!view || nextWrap === lastAppliedWrap) return;
    lastAppliedWrap = nextWrap;
    view.dispatch({
      effects: wrapCompartment.reconfigure(
        nextWrap ? EditorView.lineWrapping : [],
      ),
    });
  });

  $effect(() => {
    const nextTab: 2 | 4 = tabSize === 4 ? 4 : 2;
    if (!view || nextTab === lastAppliedTabSize) return;
    lastAppliedTabSize = nextTab;
    view.dispatch({
      effects: tabCompartment.reconfigure([
        EditorState.tabSize.of(nextTab),
        indentUnit.of(" ".repeat(nextTab)),
      ]),
    });
  });

  $effect(() => {
    const nextConflictHash = conflict?.diskHash ?? null;
    if (nextConflictHash !== lastConflictHash) {
      lastConflictHash = nextConflictHash;
      confirmingNoBackup = false;
    }
  });

  $effect(() => {
    const targetLine = initialJumpLine;
    if (targetLine === null) {
      lastConsumedJumpLine = null;
      return;
    }
    if (!view || targetLine === lastConsumedJumpLine) return;
    lastConsumedJumpLine = targetLine;
    untrack(() => {
      jumpToLine(targetLine);
      onJumpLineConsumed?.();
    });
  });
</script>

<div class={["editor-shell", { translucent }]} style:--doc-font-size={`${fontSize}px`}>
  <header class="editor-header" data-tauri-drag-region>
    <div class="header-title-group" data-tauri-drag-region>
      <span class="header-file-name">{fileName}</span>
      {#if dirty}
        <span class="unsaved-dot" role="status" aria-label="Unsaved changes"></span>
      {/if}
      {#if source.readOnly}
        <span class="readonly-tag">Read-only</span>
      {/if}
    </div>

    <div class="header-actions">
      <button
        type="button"
        class="toolbar-btn"
        aria-pressed={showPreview}
        aria-label={showPreview ? "Hide preview" : "Show preview"}
        data-tooltip
        onclick={onTogglePreview}
      >
        <Columns2 size={16} strokeWidth={1.75} />
        <span>Preview</span>
      </button>

      <button
        type="button"
        class="toolbar-btn save-btn"
        disabled={!dirty || saving || source.readOnly || conflict !== null}
        aria-label="Save changes (Cmd+S)"
        data-tooltip
        onclick={triggerSave}
      >
        <Save size={16} strokeWidth={1.75} />
        <span>{saving ? "Saving..." : "Save"}</span>
      </button>

      <button
        type="button"
        class="icon-btn"
        aria-label="Close editor (Esc)"
        data-tooltip
        onclick={onClose}
      >
        <X size={16} strokeWidth={1.75} />
      </button>
    </div>
  </header>

  {#if source.readOnly}
    <div class="editor-banner" role="status">
      <div class="banner-message">
        <Lock size={16} strokeWidth={1.75} />
        <span>{source.readOnlyReason ?? "This file is read-only."}</span>
      </div>
    </div>
  {/if}

  {#if saveError}
    <div class="editor-banner error-banner" role="alert">
      <div class="banner-message">
        <TriangleAlert size={16} strokeWidth={1.75} />
        <span>{saveError}</span>
      </div>
    </div>
  {/if}

  {#if conflict !== null}
    <div class="editor-banner conflict-banner" role="alert">
      <div class="banner-top-row">
        <div class="banner-message">
          <TriangleAlert size={16} strokeWidth={1.75} />
          <span>This file changed on disk since you loaded it.</span>
        </div>
        <div class="banner-actions">
          <button
            type="button"
            class="banner-btn"
            disabled={saving}
            onclick={onCompareConflict}
          >
            Compare
          </button>
          <button
            bind:this={keepMineButton}
            type="button"
            class="banner-btn"
            disabled={saving || source.readOnly}
            onclick={handleKeepMineClick}
          >
            Keep mine
          </button>
          <button
            type="button"
            class="banner-btn"
            disabled={saving}
            onclick={() => {
              confirmingNoBackup = false;
              onTakeTheirs();
            }}
          >
            Take theirs
          </button>
        </div>
      </div>

      {#if confirmingNoBackup}
        <div class="confirm-strip" role="alertdialog" aria-label="Confirm overwrite without backup">
          <span class="confirm-copy">
            History is off (or unavailable) — there is no backup copy of the current file.
          </span>
          <div class="banner-actions">
            <button
              bind:this={cancelConfirmButton}
              type="button"
              class="banner-btn"
              onclick={cancelKeepMineConfirm}
            >
              Cancel
            </button>
            <button
              type="button"
              class="banner-btn danger-btn"
              disabled={saving}
              onclick={confirmKeepMineWithoutBackup}
            >
              Overwrite file
            </button>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <div class="editor-split">
    <div
      class={showPreview ? "editor-pane-wrap split-left" : "editor-pane-wrap"}
      bind:this={editorHost}
      aria-label={`Markdown source editor for ${fileName}`}
    ></div>

    {#if showPreview}
      <aside class="preview-pane" aria-label="Sanitized Markdown preview">
        {#if previewDoc === null}
          <p class="preview-empty">Preview updates as you edit.</p>
        {:else if previewDoc.mode === "plainText"}
          <pre class="editor-preview-plain">{previewDoc.plainText}</pre>
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="editor-preview-doc"
            onclick={(e) => {
              const target = e.target as HTMLElement | null;
              if (target?.closest("a, button, input")) return;
              const block = target?.closest<HTMLElement>("[data-line-start]");
              const raw = block?.dataset.lineStart;
              if (!raw) return;
              const line = Number.parseInt(raw, 10);
              if (Number.isFinite(line) && line >= 1) {
                jumpToLine(line);
              }
            }}
          >{@html previewDoc.html}</div>
        {/if}
      </aside>
    {/if}
  </div>
</div>

<style>
  .editor-shell {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
    color: var(--text);
  }

  .editor-shell :global(.cm-jump-highlight) {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    transition: background-color 220ms cubic-bezier(0.2, 0, 0, 1);
  }

  @media (prefers-reduced-motion: reduce) {
    .editor-shell :global(.cm-jump-highlight) {
      transition: none;
    }
  }

  .editor-shell.translucent,
  .editor-shell.translucent .editor-header,
  .editor-shell.translucent .editor-pane-wrap,
  .editor-shell.translucent .preview-pane,
  .editor-shell.translucent :global(.cm-editor) {
    background: transparent;
  }

  .editor-shell.translucent :global(.cm-gutters),
  .editor-shell.translucent .editor-banner {
    background: color-mix(in srgb, var(--list) 38%, transparent);
  }

  .editor-shell.translucent .confirm-strip {
    background: color-mix(in srgb, var(--reader) 40%, transparent);
  }

  .editor-header {
    height: 52px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 16px;
    background: var(--reader);
    border-bottom: 1px solid var(--line);
  }

  .header-title-group {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .header-file-name {
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .unsaved-dot {
    width: 6px;
    height: 6px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--accent);
  }

  .readonly-tag {
    flex-shrink: 0;
    padding: 0 8px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 11px;
    line-height: 1;
  }

  .header-actions {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .toolbar-btn,
  .banner-btn {
    height: 28px;
    padding: 0 12px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1;
    cursor: pointer;
    white-space: nowrap;
  }

  .toolbar-btn:hover:not(:disabled),
  .banner-btn:hover:not(:disabled),
  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .toolbar-btn[aria-pressed="true"] {
    background: var(--selected);
  }

  .save-btn:not(:disabled) {
    border-color: var(--accent);
    color: var(--accent);
  }

  .danger-btn:not(:disabled) {
    background: var(--diff-del);
    color: var(--text);
  }

  .toolbar-btn:disabled,
  .banner-btn:disabled,
  .icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .icon-btn {
    width: 28px;
    height: 28px;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .icon-btn:active:not(:disabled) {
    opacity: 0.72;
  }

  .editor-banner {
    flex-shrink: 0;
    padding: 8px 16px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .error-banner {
    background: var(--diff-del);
  }

  .banner-top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px;
  }

  .banner-message {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    line-height: 1.4;
  }

  .banner-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .confirm-strip {
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px;
  }

  .confirm-copy {
    font-size: 13px;
    line-height: 1.4;
    color: var(--text);
  }

  .editor-split {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .editor-pane-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--reader);
  }

  .editor-pane-wrap.split-left {
    border-right: 1px solid var(--line);
  }

  .preview-pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding: 24px 32px;
    background: var(--reader);
  }

  .preview-empty {
    margin: 0;
    font-family: var(--ui-font);
    font-size: 13px;
    color: var(--muted);
  }

  .editor-preview-plain {
    margin: 0;
    padding: 16px;
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    font-family: var(--mono-font);
    font-size: var(--doc-font-size, 17px);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .editor-preview-doc {
    max-width: var(--doc-max-width, 72ch);
    margin: 0 auto;
    font-family: var(--doc-font-family, Charter, ui-serif, Georgia, serif);
    font-size: var(--doc-font-size, 17px);
    line-height: 1.6;
    color: var(--text);
    overflow-wrap: break-word;
  }

  .editor-preview-doc :global(h1),
  .editor-preview-doc :global(h2),
  .editor-preview-doc :global(h3),
  .editor-preview-doc :global(h4),
  .editor-preview-doc :global(h5),
  .editor-preview-doc :global(h6) {
    font-family: var(--ui-font);
    font-weight: 600;
    line-height: 1.3;
    margin: 24px 0 12px;
  }

  .editor-preview-doc :global(h1) {
    font-size: 1.7em;
    margin-top: 0;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--line);
  }

  .editor-preview-doc :global(h2) {
    font-size: 1.35em;
  }

  .editor-preview-doc :global(h3) {
    font-size: 1.15em;
  }

  .editor-preview-doc :global(p),
  .editor-preview-doc :global(ul),
  .editor-preview-doc :global(ol),
  .editor-preview-doc :global(blockquote),
  .editor-preview-doc :global(pre),
  .editor-preview-doc :global(table) {
    margin: 0 0 16px;
  }

  .editor-preview-doc :global(a) {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .editor-preview-doc :global(blockquote) {
    margin-left: 0;
    padding: 4px 0 4px 16px;
    border-left: 2px solid var(--line);
    color: var(--muted);
  }

  .editor-preview-doc :global(code) {
    font-family: var(--mono-font);
    font-size: 0.85em;
    background: var(--list);
    border: 1px solid var(--line);
    padding: 0 4px;
    border-radius: 4px;
  }

  .editor-preview-doc :global(pre) {
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 12px 16px;
    overflow-x: auto;
    line-height: 1.5;
  }

  .editor-preview-doc :global(pre code) {
    background: transparent;
    border: 0;
    padding: 0;
    font-size: 0.85em;
  }

  .editor-preview-doc :global(table) {
    width: 100%;
    border-collapse: collapse;
    font-family: var(--ui-font);
    font-size: 13px;
  }

  .editor-preview-doc :global(th),
  .editor-preview-doc :global(td) {
    text-align: left;
    padding: 8px 12px;
    border: 1px solid var(--line);
  }

  .editor-preview-doc :global(th) {
    background: var(--list);
    font-weight: 600;
  }

  .editor-preview-doc :global(hr) {
    border: 0;
    border-top: 1px solid var(--line);
    margin: 24px 0;
  }

  .editor-preview-doc :global(.doc-image) {
    display: block;
    max-width: 100%;
    height: auto;
    margin: 16px 0;
    border: 1px solid var(--line);
    border-radius: 6px;
  }
</style>
