<script lang="ts">
  import type { DocumentPaneState } from "$lib/types";

  type ElementAttachment = (node: HTMLElement) => () => void;

  const DRAG_THRESHOLD_PX = 4;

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

  const chipEls = new Map<string, HTMLElement>();
  const chipAttachments = new Map<string, ElementAttachment>();
  let dragState = $state<{
    paneId: string;
    pointerId: number;
    startX: number;
    moved: boolean;
  } | null>(null);
  let suppressNextClick = false;

  let chipEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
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

  function handlePointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2) return;
    const el = event.currentTarget as HTMLButtonElement;
    el.setPointerCapture(event.pointerId);
    dragState = {
      paneId,
      pointerId: event.pointerId,
      startX: event.clientX,
      moved: false,
    };
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    if (!dragState.moved) {
      if (Math.abs(event.clientX - dragState.startX) < DRAG_THRESHOLD_PX) {
        return;
      }
      dragState = { ...dragState, moved: true };
    }

    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(dragState.paneId);
    if (curIdx === -1) return;

    let targetIdx = curIdx;
    for (let i = 0; i < ids.length; i++) {
      const id = ids[i];
      if (id === dragState.paneId) continue;
      const el = chipEls.get(id);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      const midX = rect.left + rect.width / 2;
      if (i < curIdx && event.clientX < midX) {
        targetIdx = i;
        break;
      }
      if (i > curIdx && event.clientX > midX) {
        targetIdx = i;
      }
    }

    if (targetIdx !== curIdx) {
      const next = [...ids];
      const [moved] = next.splice(curIdx, 1);
      next.splice(targetIdx, 0, moved);
      onReorder(next);
    }
  }

  function handlePointerUp(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    const el = event.currentTarget as HTMLButtonElement;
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
  oncontextmenu={handleBarContextMenu}
>
  <div class="nav-track">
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
        title={`${entry.idx + 1}. ${entry.pane.fileName}${entry.pane.relPath ? ` — ${entry.pane.relPath}` : ""}`}
        aria-current={entry.isFocused ? "true" : undefined}
        {@attach getChipAttachment(entry.pane.paneId)}
        onpointerdown={(e) => handlePointerDown(entry.pane.paneId, e)}
        onpointermove={handlePointerMove}
        onpointerup={handlePointerUp}
        onpointercancel={handlePointerUp}
        onlostpointercapture={handlePointerUp}
        onclick={() => handleChipClick(entry.pane.paneId)}
        onkeydown={(e) => handleChipKeydown(entry.pane.paneId, e)}
      >
        <span class="nav-name">{entry.pane.fileName}</span>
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
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: min-content;
  }

  .nav-chip {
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
    opacity: 0.55;
    cursor: grabbing;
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
