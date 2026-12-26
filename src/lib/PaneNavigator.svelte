<script lang="ts">
  import { flip } from "svelte/animate";
  import { onMount, tick } from "svelte";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import {
    MOTION_DURATION_MS,
    motionEase,
    playDropSettle,
    prefersReducedMotion,
  } from "$lib/motion";
  import type { DocumentPaneState } from "$lib/types";

  type ElementAttachment = (node: HTMLElement) => () => void;

  const DRAG_THRESHOLD_PX = 5;
  const AUTO_SCROLL_EDGE_PX = 40;
  const AUTO_SCROLL_MAX_PX = 12;

  interface Props {
    panes: DocumentPaneState[];
    focusedPaneId: string | null;
    visiblePaneIds?: string[];
    minimizedPaneIds?: string[];
    translucent?: boolean;
    onSelectPane: (paneId: string) => void;
    onReorder: (ids: string[]) => void;
    onContextMenu?: (event: MouseEvent) => void;
  }

  let {
    panes,
    focusedPaneId,
    visiblePaneIds = [],
    minimizedPaneIds = [],
    translucent = false,
    onSelectPane,
    onReorder,
    onContextMenu,
  }: Props = $props();

  let visibleSet = $derived(new Set(visiblePaneIds));
  let minimizedSet = $derived(new Set(minimizedPaneIds));

  let navEl = $state<HTMLElement | null>(null);
  let trackEl = $state<HTMLDivElement | null>(null);
  const chipEls = new Map<string, HTMLElement>();
  const chipAttachments = new Map<string, ElementAttachment>();
  let dragState = $state<{
    paneId: string;
    pointerId: number;
    originalOrder: string[];
    startX: number;
    startY: number;
    grabCenterOffsetX: number;
    pointerClientX: number;
    offsetX: number;
    moved: boolean;
  } | null>(null);
  let dragWindowCleanup: (() => void) | null = null;
  let dragAutoScrollRaf: number | null = null;
  let suppressNextClick = false;

  onMount(() => {
    return () => {
      clearDragListeners();
    };
  });

  let chipEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
      displayName: formatDisplayFileName(
        pane.fileName,
        pane.relPath,
        pane.projectName,
      ),
      isFocused: pane.paneId === focusedPaneId,
      isVisible: visibleSet.has(pane.paneId),
      isMinimized: minimizedSet.has(pane.paneId),
      hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
      isDragging: dragState?.paneId === pane.paneId && dragState.moved,
    })),
  );

  $effect(() => {
    const liveIds = new Set(panes.map((p) => p.paneId));
    for (const id of chipAttachments.keys()) {
      if (!liveIds.has(id)) chipAttachments.delete(id);
    }
  });

  function getChipAttachment(paneId: string): ElementAttachment {
    const cached = chipAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      chipEls.set(paneId, node);
      return () => {
        if (chipEls.get(paneId) === node) {
          chipEls.delete(paneId);
        }
      };
    };
    chipAttachments.set(paneId, attachment);
    return attachment;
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
    if (!current || !current.moved || current.pointerId !== pointerId || !trackEl) {
      return;
    }
    const draggedEl = chipEls.get(current.paneId);
    if (!draggedEl) return;
    const freshRect = trackEl.getBoundingClientRect();
    const desiredCenterX =
      current.pointerClientX - freshRect.left - current.grabCenterOffsetX;
    const offsetX =
      desiredCenterX - (draggedEl.offsetLeft + draggedEl.offsetWidth / 2);
    dragState = {
      ...current,
      offsetX,
    };
  }

  function updateDragFromPointer(clientX: number): void {
    const current = dragState;
    if (!current || !current.moved || !trackEl) return;

    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(current.paneId);
    if (curIdx === -1) return;

    const trackRect = trackEl.getBoundingClientRect();
    const px = clientX - trackRect.left;

    // Use layout offsetLeft/offsetWidth so active flip animations never perturb swap checks.
    let targetIdx = curIdx;
    for (let i = 0; i < ids.length; i++) {
      const id = ids[i];
      if (id === current.paneId) continue;
      const el = chipEls.get(id);
      if (!el) continue;
      const midX = el.offsetLeft + el.offsetWidth / 2;
      if (i < curIdx && px < midX) {
        targetIdx = i;
        break;
      }
      if (i > curIdx && px > midX) {
        targetIdx = i;
      }
    }

    const pointerId = current.pointerId;
    dragState = {
      ...current,
      pointerClientX: clientX,
    };

    if (targetIdx !== curIdx) {
      const next = [...ids];
      const [moved] = next.splice(curIdx, 1);
      next.splice(targetIdx, 0, moved);
      onReorder(next);
      // Wait for Svelte to move the DOM slot before reading offsetLeft.
      void tick().then(() => syncDraggedOffset(pointerId));
    } else {
      syncDraggedOffset(pointerId);
    }
  }

  function stepAutoScroll(): void {
    const current = dragState;
    if (!current || !current.moved || !navEl) {
      dragAutoScrollRaf = null;
      return;
    }
    const rect = navEl.getBoundingClientRect();
    let deltaX = 0;
    if (current.pointerClientX < rect.left + AUTO_SCROLL_EDGE_PX) {
      const ratio = Math.min(
        1,
        (rect.left + AUTO_SCROLL_EDGE_PX - current.pointerClientX) /
          AUTO_SCROLL_EDGE_PX,
      );
      deltaX = -Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
    } else if (current.pointerClientX > rect.right - AUTO_SCROLL_EDGE_PX) {
      const ratio = Math.min(
        1,
        (current.pointerClientX - (rect.right - AUTO_SCROLL_EDGE_PX)) /
          AUTO_SCROLL_EDGE_PX,
      );
      deltaX = Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
    }
    if (deltaX !== 0) {
      const prev = navEl.scrollLeft;
      navEl.scrollLeft += deltaX;
      if (navEl.scrollLeft !== prev) {
        updateDragFromPointer(current.pointerClientX);
      }
    }
    dragAutoScrollRaf = requestAnimationFrame(stepAutoScroll);
  }

  function finishDrag(cancelled: boolean): void {
    const current = dragState;
    clearDragListeners();
    if (!current) return;
    const wasDrag = current.moved;
    const draggedEl = chipEls.get(current.paneId);
    const fromTransform = `translate3d(${current.offsetX}px, 0, 0) scale(1.03)`;
    dragState = null;

    if (wasDrag) {
      suppressNextClick = true;
      setTimeout(() => {
        suppressNextClick = false;
      }, 0);
      if (cancelled) {
        const curIds = panes.map((p) => p.paneId);
        const changed =
          curIds.length !== current.originalOrder.length ||
          curIds.some((id, idx) => id !== current.originalOrder[idx]);
        if (changed) onReorder(current.originalOrder);
      }
      playDropSettle(draggedEl, fromTransform);
    }
  }

  function handlePointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2 || !trackEl) return;
    const el = chipEls.get(paneId);
    if (!el) return;

    clearDragListeners();
    const trackRect = trackEl.getBoundingClientRect();
    const grabCenterOffsetX =
      event.clientX - trackRect.left - (el.offsetLeft + el.offsetWidth / 2);

    dragState = {
      paneId,
      pointerId: event.pointerId,
      originalOrder: panes.map((p) => p.paneId),
      startX: event.clientX,
      startY: event.clientY,
      grabCenterOffsetX,
      pointerClientX: event.clientX,
      offsetX: 0,
      moved: false,
    };

    const onWindowMove = (moveEvent: PointerEvent) => {
      if (!dragState || moveEvent.pointerId !== dragState.pointerId) return;
      if (!dragState.moved) {
        const dx = moveEvent.clientX - dragState.startX;
        const dy = moveEvent.clientY - dragState.startY;
        if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
        dragState = { ...dragState, moved: true };
        dragAutoScrollRaf = requestAnimationFrame(stepAutoScroll);
      }
      moveEvent.preventDefault();
      updateDragFromPointer(moveEvent.clientX);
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
  }

  function handleChipClick(paneId: string): void {
    if (suppressNextClick) {
      suppressNextClick = false;
      return;
    }
    onSelectPane(paneId);
  }

  function handleChipKeydown(paneId: string, event: KeyboardEvent): void {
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
    onReorder(next);
  }

  function handleBarContextMenu(event: MouseEvent): void {
    if (!onContextMenu) return;
    event.preventDefault();
    event.stopPropagation();
    onContextMenu(event);
  }
</script>

<nav
  class={["pane-navigator", { translucent, dragging: dragState?.moved }]}
  aria-label="Open panes navigator"
  bind:this={navEl}
  oncontextmenu={handleBarContextMenu}
>
  <div class="nav-track" bind:this={trackEl}>
    {#each chipEntries as entry (entry.pane.paneId)}
      <button
        type="button"
        class={[
          "nav-chip",
          {
            focused: entry.isFocused,
            visible: entry.isVisible,
            minimized: entry.isMinimized,
            dragging: entry.isDragging,
          },
        ]}
        style:transform={entry.isDragging && dragState
          ? `translate3d(${dragState.offsetX}px, 0, 0) scale(1.03)`
          : undefined}
        animate:flip={{
          duration: entry.isDragging || prefersReducedMotion() ? 0 : MOTION_DURATION_MS,
          easing: motionEase,
        }}
        title={`${entry.idx + 1}. ${entry.displayName}${entry.pane.relPath ? ` — ${entry.pane.relPath}` : ""}`}
        aria-current={entry.isFocused ? "true" : undefined}
        {@attach getChipAttachment(entry.pane.paneId)}
        onpointerdown={(e) => handlePointerDown(entry.pane.paneId, e)}
        onclick={() => handleChipClick(entry.pane.paneId)}
        onkeydown={(e) => handleChipKeydown(entry.pane.paneId, e)}
      >
        <span class="nav-name">{entry.displayName}</span>
        {#if entry.pane.editorDirty}
          <span class="nav-dot dot-unsaved" aria-label="Unsaved"></span>
        {/if}
        {#if entry.hasChanges}
          <span class="nav-dot dot-changed" aria-label="Changed"></span>
        {/if}
      </button>
    {/each}
  </div>
</nav>

<style>
  .pane-navigator {
    height: 36px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    padding: 0 8px;
    border-top: 1px solid var(--line);
    background: var(--list);
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
  }

  .pane-navigator::-webkit-scrollbar {
    display: none;
  }

  .pane-navigator.translucent {
    background: color-mix(in srgb, var(--list) 40%, transparent);
  }

  .pane-navigator.dragging {
    cursor: grabbing;
    user-select: none;
  }

  .nav-track {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: min-content;
  }

  .nav-chip {
    position: relative;
    appearance: none;
    height: 24px;
    max-width: 180px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    flex-shrink: 0;
    touch-action: none;
    transform-origin: center center;
    transition:
      background-color var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1)),
      border-color var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1)),
      box-shadow var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
  }

  .nav-chip:hover {
    background: var(--selected);
    color: var(--text);
  }

  .nav-chip.visible {
    background: color-mix(in srgb, var(--selected) 72%, transparent);
    color: var(--text);
  }

  .nav-chip.focused {
    border-color: var(--accent);
    color: var(--text);
    font-weight: 600;
  }

  .nav-chip.minimized {
    opacity: 0.65;
  }

  .nav-chip.dragging {
    z-index: 20;
    pointer-events: none;
    cursor: grabbing;
    border-color: var(--accent);
    background: var(--reader);
    color: var(--text);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.18);
    transition: none;
  }

  .nav-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-dot {
    width: 6px;
    height: 6px;
    flex-shrink: 0;
    border-radius: 50%;
  }

  .dot-unsaved {
    background: var(--accent);
  }

  .dot-changed {
    background: transparent;
    border: 1.5px solid var(--accent);
  }
</style>
