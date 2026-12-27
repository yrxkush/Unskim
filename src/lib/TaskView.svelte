<script lang="ts">
  import { flip } from "svelte/animate";
  import { onMount, tick } from "svelte";
  import type { TransitionConfig } from "svelte/transition";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import X from "@lucide/svelte/icons/x";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import {
    MOTION_DURATION_MS,
    motionDuration,
    motionEase,
    playDropSettle,
    prefersReducedMotion,
  } from "$lib/motion";
  import type { DocumentPaneState } from "$lib/types";

  type ElementAttachment = (node: HTMLElement) => () => void;

  const MAX_PREVIEW_CHARS = 280;
  const AUTO_SCROLL_EDGE_PX = 48;
  const AUTO_SCROLL_MAX_PX = 14;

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
  let sectionEl = $state<HTMLElement | null>(null);
  let gridEl = $state<HTMLDivElement | null>(null);
  const tileEls = new Map<string, HTMLElement>();
  const tileBtnEls = new Map<string, HTMLElement>();
  const tileAttachments = new Map<string, ElementAttachment>();
  const tileBtnAttachments = new Map<string, ElementAttachment>();

  let dragState = $state<{
    paneId: string;
    pointerId: number;
    originalOrder: string[];
    grabCenterOffsetX: number;
    grabCenterOffsetY: number;
    pointerClientX: number;
    pointerClientY: number;
    offsetX: number;
    offsetY: number;
  } | null>(null);
  let dragWindowCleanup: (() => void) | null = null;
  let dragAutoScrollRaf: number | null = null;

  let tileEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
      displayName: formatDisplayFileName(
        pane.fileName,
        pane.relPath,
        pane.projectName,
      ),
      isSelected: idx === selectedIndex,
      isFocused: pane.paneId === focusedPaneId,
      hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
      modTime:
        pane.indexedFileId !== null
          ? formatRelativeTime(modifiedAtByFileId[pane.indexedFileId])
          : "",
      folder: folderLabel(pane),
      preview: extractPlainPreview(pane),
      isDragging: dragState?.paneId === pane.paneId,
    })),
  );

  function taskViewTransition(_node: Element): TransitionConfig {
    return {
      duration: motionDuration(),
      easing: motionEase,
      css: (t) => `opacity: ${t}; transform: scale(${0.97 + 0.03 * t});`,
    };
  }

  onMount(() => {
    const initialIdx = panes.findIndex((p) => p.paneId === focusedPaneId);
    selectedIndex = initialIdx >= 0 ? initialIdx : 0;
    queueMicrotask(() => {
      const target = panes[selectedIndex];
      if (target) tileBtnEls.get(target.paneId)?.focus();
      else sectionEl?.focus();
    });
    return () => {
      clearDragListeners();
    };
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

  function stopAutoScroll(): void {
    if (dragAutoScrollRaf !== null) {
      cancelAnimationFrame(dragAutoScrollRaf);
      dragAutoScrollRaf = null;
    }
  }

  function clearDragListeners(): void {
    stopAutoScroll();
    if (dragWindowCleanup) {
      dragWindowCleanup();
      dragWindowCleanup = null;
    }
  }

  function syncDraggedOffset(pointerId: number): void {
    const current = dragState;
    if (!current || current.pointerId !== pointerId || !gridEl) return;
    const draggedEl = tileEls.get(current.paneId);
    if (!draggedEl) return;
    const freshRect = gridEl.getBoundingClientRect();
    const desiredCenterX =
      current.pointerClientX - freshRect.left - current.grabCenterOffsetX;
    const desiredCenterY =
      current.pointerClientY - freshRect.top - current.grabCenterOffsetY;
    const offsetX =
      desiredCenterX - (draggedEl.offsetLeft + draggedEl.offsetWidth / 2);
    const offsetY =
      desiredCenterY - (draggedEl.offsetTop + draggedEl.offsetHeight / 2);
    dragState = {
      ...current,
      offsetX,
      offsetY,
    };
  }

  function updateDragFromPointer(clientX: number, clientY: number): void {
    const current = dragState;
    if (!current || !gridEl) return;

    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(current.paneId);
    if (curIdx === -1) return;

    const gridRect = gridEl.getBoundingClientRect();
    const px = clientX - gridRect.left;
    const py = clientY - gridRect.top;

    // Hit-test against layout offsetLeft/offsetTop so flip transforms never cause swap jitter.
    let hitIdx = -1;
    for (let i = 0; i < ids.length; i++) {
      const el = tileEls.get(ids[i]);
      if (!el) continue;
      if (
        px >= el.offsetLeft &&
        px <= el.offsetLeft + el.offsetWidth &&
        py >= el.offsetTop &&
        py <= el.offsetTop + el.offsetHeight
      ) {
        hitIdx = i;
        break;
      }
    }

    const pointerId = current.pointerId;
    dragState = {
      ...current,
      pointerClientX: clientX,
      pointerClientY: clientY,
    };

    if (hitIdx !== -1 && hitIdx !== curIdx) {
      const next = [...ids];
      const [moved] = next.splice(curIdx, 1);
      next.splice(hitIdx, 0, moved);
      selectedIndex = hitIdx;
      onReorder(next);
      // Wait for Svelte to move the DOM slot before reading offsetLeft/offsetTop.
      void tick().then(() => syncDraggedOffset(pointerId));
    } else {
      syncDraggedOffset(pointerId);
    }
  }

  function stepAutoScroll(): void {
    const current = dragState;
    if (!current || !sectionEl) {
      dragAutoScrollRaf = null;
      return;
    }
    const rect = sectionEl.getBoundingClientRect();
    let deltaY = 0;
    if (current.pointerClientY < rect.top + AUTO_SCROLL_EDGE_PX) {
      const ratio = Math.min(
        1,
        (rect.top + AUTO_SCROLL_EDGE_PX - current.pointerClientY) /
          AUTO_SCROLL_EDGE_PX,
      );
      deltaY = -Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
    } else if (current.pointerClientY > rect.bottom - AUTO_SCROLL_EDGE_PX) {
      const ratio = Math.min(
        1,
        (current.pointerClientY - (rect.bottom - AUTO_SCROLL_EDGE_PX)) /
          AUTO_SCROLL_EDGE_PX,
      );
      deltaY = Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
    }
    if (deltaY !== 0) {
      const prev = sectionEl.scrollTop;
      sectionEl.scrollTop += deltaY;
      if (sectionEl.scrollTop !== prev) {
        updateDragFromPointer(current.pointerClientX, current.pointerClientY);
      }
    }
    dragAutoScrollRaf = requestAnimationFrame(stepAutoScroll);
  }

  function finishDrag(cancelled: boolean): void {
    const current = dragState;
    clearDragListeners();
    if (!current) return;
    const draggedEl = tileEls.get(current.paneId);
    const fromTransform = `translate3d(${current.offsetX}px, ${current.offsetY}px, 0) scale(1.03)`;
    dragState = null;

    if (cancelled) {
      const curIds = panes.map((p) => p.paneId);
      const changed =
        curIds.length !== current.originalOrder.length ||
        curIds.some((id, idx) => id !== current.originalOrder[idx]);
      if (changed) {
        onReorder(current.originalOrder);
        const restoredIdx = current.originalOrder.indexOf(current.paneId);
        if (restoredIdx >= 0) selectedIndex = restoredIdx;
      }
    }
    playDropSettle(draggedEl, fromTransform);
  }

  function handleGripPointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2 || !gridEl) return;
    const tileEl = tileEls.get(paneId);
    if (!tileEl) return;
    event.preventDefault();
    event.stopPropagation();

    clearDragListeners();
    const gridRect = gridEl.getBoundingClientRect();
    const grabCenterOffsetX =
      event.clientX - gridRect.left - (tileEl.offsetLeft + tileEl.offsetWidth / 2);
    const grabCenterOffsetY =
      event.clientY - gridRect.top - (tileEl.offsetTop + tileEl.offsetHeight / 2);

    dragState = {
      paneId,
      pointerId: event.pointerId,
      originalOrder: panes.map((p) => p.paneId),
      grabCenterOffsetX,
      grabCenterOffsetY,
      pointerClientX: event.clientX,
      pointerClientY: event.clientY,
      offsetX: 0,
      offsetY: 0,
    };

    const onWindowMove = (moveEvent: PointerEvent) => {
      if (!dragState || moveEvent.pointerId !== dragState.pointerId) return;
      moveEvent.preventDefault();
      updateDragFromPointer(moveEvent.clientX, moveEvent.clientY);
    };
    const onWindowUp = (upEvent: PointerEvent) => {
      if (!dragState || upEvent.pointerId !== dragState.pointerId) return;
      finishDrag(false);
    };
    const onWindowCancel = (cancelEvent: PointerEvent) => {
      if (!dragState || cancelEvent.pointerId !== dragState.pointerId) return;
      finishDrag(true);
    };
    const onWindowBlur = () => {
      finishDrag(false);
    };
    const onWindowKeydown = (keyEvent: KeyboardEvent) => {
      if (keyEvent.key === "Escape" && dragState) {
        keyEvent.preventDefault();
        keyEvent.stopPropagation();
        finishDrag(true);
      }
    };

    window.addEventListener("pointermove", onWindowMove, { passive: false });
    window.addEventListener("pointerup", onWindowUp);
    window.addEventListener("pointercancel", onWindowCancel);
    window.addEventListener("blur", onWindowBlur);
    window.addEventListener("keydown", onWindowKeydown, true);

    dragWindowCleanup = () => {
      window.removeEventListener("pointermove", onWindowMove);
      window.removeEventListener("pointerup", onWindowUp);
      window.removeEventListener("pointercancel", onWindowCancel);
      window.removeEventListener("blur", onWindowBlur);
      window.removeEventListener("keydown", onWindowKeydown, true);
    };

    dragAutoScrollRaf = requestAnimationFrame(stepAutoScroll);
  }

  function handleGripKeydown(paneId: string, event: KeyboardEvent): void {
    if (
      !event.altKey ||
      (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(paneId);
    const nextIdx =
      event.key === "ArrowLeft"
        ? Math.max(0, curIdx - 1)
        : Math.min(ids.length - 1, curIdx + 1);
    if (curIdx === -1 || nextIdx === curIdx) return;
    const next = [...ids];
    const [moved] = next.splice(curIdx, 1);
    next.splice(nextIdx, 0, moved);
    selectedIndex = nextIdx;
    onReorder(next);
  }

  function handleTileClick(paneId: string): void {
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
      if (
        (event.target as HTMLElement | null)?.closest(".tile-close-btn") ||
        (event.target as HTMLElement | null)?.closest(".tile-grip-btn")
      ) {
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
  class={["task-view", { translucent, dragging: dragState !== null }]}
  aria-label="Task view"
  tabindex="-1"
  bind:this={sectionEl}
  transition:taskViewTransition
  onkeydown={handleKeydown}
>
  <div
    class="task-grid"
    style:grid-template-columns={`repeat(${cols}, minmax(0, 1fr))`}
    style:grid-template-rows={`repeat(${rows}, minmax(0, 1fr))`}
    bind:this={gridEl}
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
        style:transform={entry.isDragging && dragState
          ? `translate3d(${dragState.offsetX}px, ${dragState.offsetY}px, 0) scale(1.03)`
          : undefined}
        animate:flip={{
          duration: entry.isDragging || prefersReducedMotion() ? 0 : MOTION_DURATION_MS,
          easing: motionEase,
        }}
        {@attach getTileAttachment(entry.pane.paneId)}
      >
        <button
          type="button"
          class="tile-open-btn"
          tabindex={entry.isSelected ? 0 : -1}
          aria-label={`${entry.idx + 1}. ${entry.displayName}`}
          {@attach getTileBtnAttachment(entry.pane.paneId)}
          onfocus={() => (selectedIndex = entry.idx)}
          onclick={() => handleTileClick(entry.pane.paneId)}
        >
          <span class="tile-header">
            <span class="tile-num">{entry.idx + 1}</span>
            <span class="tile-name">{entry.displayName}</span>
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
          class="tile-grip-btn"
          aria-label={`Reorder ${entry.displayName}`}
          title="Drag to reorder (or Alt+Arrow)"
          onpointerdown={(e) => handleGripPointerDown(entry.pane.paneId, e)}
          onkeydown={(e) => handleGripKeydown(entry.pane.paneId, e)}
        >
          <GripVertical size={16} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="tile-close-btn"
          aria-label={`Close ${entry.displayName}`}
          onclick={() => onClosePane(entry.pane.paneId)}
        >
          <X size={16} strokeWidth={1.75} />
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
    overflow-y: auto;
  }

  .task-view.translucent {
    background: transparent;
  }

  .task-view.dragging {
    cursor: grabbing;
    user-select: none;
  }

  .task-grid {
    position: relative;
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
    transform-origin: center center;
    transition:
      background-color var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1)),
      box-shadow var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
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
    z-index: 20;
    pointer-events: none;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.22);
    border-color: var(--accent);
    transition: none;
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
    padding-left: 30px;
    padding-right: 30px;
    flex-shrink: 0;
  }

  .tile-grip-btn {
    position: absolute;
    top: 8px;
    left: 8px;
    appearance: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: grab;
    touch-action: none;
    z-index: 2;
  }

  .tile-grip-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tile-grip-btn:active {
    cursor: grabbing;
    opacity: 0.72;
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
    top: 8px;
    right: 8px;
    appearance: none;
    width: 28px;
    height: 28px;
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

  .tile-close-btn:active {
    opacity: 0.72;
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
