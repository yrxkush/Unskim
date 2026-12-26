<script lang="ts">
  import { onMount } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import type { DocumentPaneState } from "$lib/types";

  type ElementAttachment = (node: HTMLElement) => () => void;

  const DRAG_THRESHOLD_PX = 5;
  const MAX_PREVIEW_CHARS = 280;

  interface Props {
    panes: DocumentPaneState[];
    focusedPaneId: string | null;
    modifiedAtByFileId?: Record<number, number>;
    translucent?: boolean;
    onOpenPane: (paneId: string) => void;
    onClosePane: (paneId: string) => void;
    onReorder: (ids: string[]) => void;
    onCloseView: () => void;
  }

  let {
    panes,
    focusedPaneId,
    modifiedAtByFileId = {},
    translucent = false,
    onOpenPane,
    onClosePane,
    onReorder,
    onCloseView,
  }: Props = $props();

  let cols = $derived(panes.length <= 4 ? 2 : panes.length <= 6 ? 3 : 4);
  let rows = $derived(Math.max(1, Math.ceil(panes.length / cols)));

  let selectedIndex = $state(0);
  let gridEl = $state<HTMLElement | null>(null);
  const tileEls = new Map<string, HTMLElement>();
  const tileBtnEls = new Map<string, HTMLElement>();
  const tileAttachments = new Map<string, ElementAttachment>();
  const tileBtnAttachments = new Map<string, ElementAttachment>();

  let dragState = $state<{
    paneId: string;
    pointerId: number;
    startX: number;
    startY: number;
    moved: boolean;
  } | null>(null);
  let suppressNextClick = false;

  let tileEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
      isSelected: idx === selectedIndex,
      isFocused: pane.paneId === focusedPaneId,
      hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
      modTime:
        pane.indexedFileId !== null
          ? formatRelativeTime(modifiedAtByFileId[pane.indexedFileId])
          : "",
      folder: folderLabel(pane),
      preview: extractPlainPreview(pane),
      isDragging: dragState?.paneId === pane.paneId && dragState.moved,
    })),
  );

  onMount(() => {
    const initialIdx = panes.findIndex((p) => p.paneId === focusedPaneId);
    selectedIndex = initialIdx >= 0 ? initialIdx : 0;
    queueMicrotask(() => {
      const target = panes[selectedIndex];
      if (target) tileBtnEls.get(target.paneId)?.focus();
      else gridEl?.focus();
    });
  });

  $effect(() => {
    if (selectedIndex >= panes.length) {
      selectedIndex = Math.max(0, panes.length - 1);
    }
  });

  $effect(() => {
    const liveIds = new Set(panes.map((p) => p.paneId));
    for (const id of tileAttachments.keys()) {
      if (!liveIds.has(id)) tileAttachments.delete(id);
    }
    for (const id of tileBtnAttachments.keys()) {
      if (!liveIds.has(id)) tileBtnAttachments.delete(id);
    }
  });

  function getTileAttachment(paneId: string): ElementAttachment {
    const cached = tileAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      tileEls.set(paneId, node);
      return () => {
        if (tileEls.get(paneId) === node) tileEls.delete(paneId);
      };
    };
    tileAttachments.set(paneId, attachment);
    return attachment;
  }

  function getTileBtnAttachment(paneId: string): ElementAttachment {
    const cached = tileBtnAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      tileBtnEls.set(paneId, node);
      return () => {
        if (tileBtnEls.get(paneId) === node) tileBtnEls.delete(paneId);
      };
    };
    tileBtnAttachments.set(paneId, attachment);
    return attachment;
  }

  function decodeEntities(raw: string): string {
    return raw
      .replace(/&nbsp;/gi, " ")
      .replace(/&amp;/gi, "&")
      .replace(/&lt;/gi, "<")
      .replace(/&gt;/gi, ">")
      .replace(/&quot;/gi, '"')
      .replace(/&#39;|&apos;/gi, "'");
  }

  // Lightweight plain-text snippet without mounting Markdown, Mermaid, or CodeMirror.
  function extractPlainPreview(pane: DocumentPaneState): string {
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
    if (collapsed.length <= MAX_PREVIEW_CHARS) return collapsed;
    return `${collapsed.slice(0, MAX_PREVIEW_CHARS).trimEnd()}…`;
  }

  function folderLabel(pane: DocumentPaneState): string {
    const parts = pane.relPath.split(/[\\/]/).filter(Boolean);
    if (parts.length >= 2) {
      return pane.projectName
        ? `${pane.projectName} / ${parts[parts.length - 2]}`
        : parts[parts.length - 2];
    }
    return pane.projectName || "File";
  }

  function formatRelativeTime(unixSecs: number | undefined): string {
    if (!unixSecs) return "";
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSecs);
    if (diff < 60) return "now";
    if (diff < 3600) return `${Math.floor(diff / 60)}m`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
    return `${Math.floor(diff / 86400)}d`;
  }

  function handlePointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2) return;
    if ((event.target as HTMLElement | null)?.closest(".tile-close-btn")) {
      return;
    }
    const el = event.currentTarget as HTMLElement;
    el.setPointerCapture(event.pointerId);
    dragState = {
      paneId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      moved: false,
    };
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    if (!dragState.moved) {
      const dx = event.clientX - dragState.startX;
      const dy = event.clientY - dragState.startY;
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
      dragState = { ...dragState, moved: true };
    }

    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(dragState.paneId);
    if (curIdx === -1) return;

    let hitIdx = -1;
    for (let i = 0; i < ids.length; i++) {
      const el = tileEls.get(ids[i]);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (
        event.clientX >= rect.left &&
        event.clientX <= rect.right &&
        event.clientY >= rect.top &&
        event.clientY <= rect.bottom
      ) {
        hitIdx = i;
        break;
      }
    }

    if (hitIdx !== -1 && hitIdx !== curIdx) {
      const next = [...ids];
      const [moved] = next.splice(curIdx, 1);
      next.splice(hitIdx, 0, moved);
      selectedIndex = hitIdx;
      onReorder(next);
    }
  }

  function handlePointerUp(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    const el = event.currentTarget as HTMLElement;
    if (el.hasPointerCapture(event.pointerId)) {
      el.releasePointerCapture(event.pointerId);
    }
    const wasDrag = dragState.moved;
    dragState = null;
    if (wasDrag) {
      suppressNextClick = true;
      setTimeout(() => {
        suppressNextClick = false;
      }, 0);
    }
  }

  function handleTileClick(paneId: string): void {
    if (suppressNextClick) {
      suppressNextClick = false;
      return;
    }
    onOpenPane(paneId);
  }

  function moveSelection(nextIdx: number): void {
    const clamped = Math.max(0, Math.min(panes.length - 1, nextIdx));
    selectedIndex = clamped;
    const target = panes[clamped];
    if (target) tileBtnEls.get(target.paneId)?.focus();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCloseView();
      return;
    }
    if (event.metaKey || event.ctrlKey) return;

    if (
      event.altKey &&
      (event.key === "ArrowLeft" || event.key === "ArrowRight")
    ) {
      event.preventDefault();
      event.stopPropagation();
      const pane = panes[selectedIndex];
      if (!pane) return;
      const ids = panes.map((p) => p.paneId);
      const nextIdx =
        event.key === "ArrowLeft"
          ? Math.max(0, selectedIndex - 1)
          : Math.min(ids.length - 1, selectedIndex + 1);
      if (nextIdx === selectedIndex) return;
      const next = [...ids];
      const [moved] = next.splice(selectedIndex, 1);
      next.splice(nextIdx, 0, moved);
      selectedIndex = nextIdx;
      onReorder(next);
      return;
    }

    if (event.key === "ArrowRight") {
      event.preventDefault();
      moveSelection(selectedIndex + 1);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      moveSelection(selectedIndex - 1);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      moveSelection(selectedIndex + cols);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      moveSelection(selectedIndex - cols);
    } else if (event.key === "Enter" || event.key === " ") {
      if ((event.target as HTMLElement | null)?.closest(".tile-close-btn")) {
        return;
      }
      const target = panes[selectedIndex];
      if (!target) return;
      event.preventDefault();
      onOpenPane(target.paneId);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class={["task-view", { translucent, dragging: dragState?.moved }]}
  aria-label="Task view"
  tabindex="-1"
  bind:this={gridEl}
  onkeydown={handleKeydown}
>
  <div
    class="task-grid"
    style:grid-template-columns={`repeat(${cols}, minmax(0, 1fr))`}
    style:grid-template-rows={`repeat(${rows}, minmax(0, 1fr))`}
  >
    {#each tileEntries as entry (entry.pane.paneId)}
      <article
        class={[
          "task-tile",
          {
            selected: entry.isSelected,
            focused: entry.isFocused,
            dragging: entry.isDragging,
          },
        ]}
        {@attach getTileAttachment(entry.pane.paneId)}
        onpointerdown={(e) => handlePointerDown(entry.pane.paneId, e)}
        onpointermove={handlePointerMove}
        onpointerup={handlePointerUp}
        onpointercancel={handlePointerUp}
        onlostpointercapture={handlePointerUp}
      >
        <button
          type="button"
          class="tile-open-btn"
          tabindex={entry.isSelected ? 0 : -1}
          aria-label={`${entry.idx + 1}. ${entry.pane.fileName}`}
          {@attach getTileBtnAttachment(entry.pane.paneId)}
          onfocus={() => (selectedIndex = entry.idx)}
          onclick={() => handleTileClick(entry.pane.paneId)}
        >
          <span class="tile-header">
            <span class="tile-num">{entry.idx + 1}</span>
            <span class="tile-name">{entry.pane.fileName}</span>
            {#if entry.pane.editorDirty}
              <span class="tile-dot dot-unsaved" aria-label="Unsaved"></span>
            {/if}
            {#if entry.hasChanges}
              <span class="tile-dot dot-changed" aria-label="Changed"></span>
            {/if}
            {#if entry.pane.fileMissing}
              <span class="tile-missing">missing</span>
            {/if}
          </span>

          <span class="tile-meta">
            <span class="tile-folder">{entry.folder}</span>
            {#if entry.modTime}
              <span class="tile-time">{entry.modTime}</span>
            {/if}
          </span>

          <span class="tile-preview">{entry.preview}</span>
        </button>

        <button
          type="button"
          class="tile-close-btn"
          aria-label={`Close ${entry.pane.fileName}`}
          onclick={() => onClosePane(entry.pane.paneId)}
        >
          <X size={14} strokeWidth={1.75} />
        </button>
      </article>
    {/each}
  </div>
</section>

<style>
  .task-view {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    padding: 16px;
    background: var(--sidebar);
    animation: task-view-in 120ms ease-out;
  }

  .task-view.translucent {
    background: transparent;
  }

  .task-view.dragging {
    cursor: grabbing;
    user-select: none;
  }

  @keyframes task-view-in {
    from {
      opacity: 0;
      transform: scale(0.985);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .task-view {
      animation: none;
    }
  }

  .task-grid {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: grid;
    gap: 12px;
  }

  .task-tile {
    position: relative;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--reader);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    touch-action: none;
  }

  .task-view.translucent .task-tile {
    background: color-mix(in srgb, var(--reader) 48%, transparent);
  }

  .task-tile:hover {
    background: var(--list);
  }

  .task-view.translucent .task-tile:hover {
    background: color-mix(in srgb, var(--selected) 48%, transparent);
  }

  .task-tile.selected {
    border-color: var(--accent);
    outline: 2px solid color-mix(in srgb, var(--accent) 45%, transparent);
    outline-offset: -1px;
  }

  .task-tile.dragging {
    opacity: 0.6;
    cursor: grabbing;
  }

  .tile-open-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: inherit;
    font-family: inherit;
    text-align: left;
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    cursor: pointer;
  }

  .tile-open-btn:focus-visible {
    outline: none;
  }

  .tile-header {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding-right: 28px;
    flex-shrink: 0;
  }

  .tile-num {
    min-width: 20px;
    height: 20px;
    padding: 0 4px;
    border-radius: 4px;
    border: 1px solid var(--line);
    background: var(--list);
    color: var(--muted);
    font-family: var(--mono-font);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tile-name {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .dot-unsaved {
    background: var(--accent);
  }

  .dot-changed {
    background: transparent;
    border: 1.5px solid var(--accent);
  }

  .tile-missing {
    font-size: 11px;
    color: var(--muted);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
    flex-shrink: 0;
  }

  .tile-close-btn {
    position: absolute;
    top: 10px;
    right: 10px;
    appearance: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    z-index: 2;
  }

  .tile-close-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tile-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .tile-folder {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-time {
    font-family: var(--mono-font);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .tile-preview {
    flex: 1;
    min-height: 0;
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1.5;
    color: var(--muted);
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    overflow-wrap: anywhere;
  }
</style>
