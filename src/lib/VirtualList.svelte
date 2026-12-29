<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import Files from "@lucide/svelte/icons/files";
  import FileText from "@lucide/svelte/icons/file-text";
  import Pin from "@lucide/svelte/icons/pin";
  import {
    formatDisplayFileName,
    formatParentFolder,
    isNestedSpecialFile,
    splitRelPathParts,
  } from "$lib/fileLabels";
  import FileHoverCard, { type HoverCardData } from "$lib/FileHoverCard.svelte";
  import type { FileRow, RowDensity } from "$lib/types";

  const VIRTUAL_THRESHOLD = 200;
  const COMFORTABLE_ROW_HEIGHT = 66;
  const COMPACT_ROW_HEIGHT = 32;
  const ROW_GAP = 4;
  const OVERSCAN = 8;
  const HOLD_SELECT_DELAY_MS = 220;
  const DRAG_THRESHOLD_PX = 6;
  const AUTOSCROLL_EDGE_PX = 36;
  const AUTOSCROLL_STEP_PX = 10;

  interface FlattenedRow {
    item: FileRow;
    sourceIndex: number;
    stackHead: boolean;
    stackCount: number;
    stackChild: boolean;
    stackKey: string | null;
  }

  export interface FileDragState {
    active: boolean;
    count: number;
    overReader: boolean;
  }

  interface Props {
    items: FileRow[];
    selectedIndex: number;
    activeFileId: number | null;
    selectedIds?: number[];
    selectionAnchorIndex?: number | null;
    density?: RowDensity;
    inProjectView?: boolean;
    groupStacks?: boolean;
    onSelect: (index: number) => void;
    onOpen: (fileId: number, index: number) => void;
    onOpenDiff?: (fileId: number, index: number) => void;
    onSelectionChange?: (ids: number[], anchorIndex: number) => void;
    onRowContextMenu?: (item: FileRow, index: number, event: MouseEvent) => void;
    onDropOpenFiles?: (fileIds: number[]) => void;
    onDragStateChange?: (state: FileDragState) => void;
  }

  let {
    items,
    selectedIndex,
    activeFileId,
    selectedIds,
    selectionAnchorIndex = null,
    density = "comfortable",
    inProjectView = false,
    groupStacks = true,
    onSelect,
    onOpen,
    onOpenDiff,
    onSelectionChange,
    onRowContextMenu,
    onDropOpenFiles,
    onDragStateChange,
  }: Props = $props();

  let expandedStacks = $state<Set<string>>(new Set());

  function effectiveTriage(item: FileRow): "none" | "fyi" | "decision" {
    if (item.triageOverride && item.triageOverride !== "none") {
      return item.triageOverride;
    }
    return item.triageLevel ?? "none";
  }

  function toggleStack(key: string): void {
    const next = new Set(expandedStacks);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    expandedStacks = next;
  }

  let flattened = $derived.by<FlattenedRow[]>(() => {
    if (!groupStacks) {
      return items.map((item, sourceIndex) => ({
        item,
        sourceIndex,
        stackHead: false,
        stackCount: 0,
        stackChild: false,
        stackKey: null,
      }));
    }
    const groups = new Map<string, Array<{ item: FileRow; sourceIndex: number }>>();
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (!it.stackKey) continue;
      const gKey = `${it.projectId}:${it.stackKey}`;
      let arr = groups.get(gKey);
      if (!arr) {
        arr = [];
        groups.set(gKey, arr);
      }
      arr.push({ item: it, sourceIndex: i });
    }
    const emittedGroups = new Set<string>();
    const out: FlattenedRow[] = [];
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (!it.stackKey) {
        out.push({
          item: it,
          sourceIndex: i,
          stackHead: false,
          stackCount: 0,
          stackChild: false,
          stackKey: null,
        });
        continue;
      }
      const gKey = `${it.projectId}:${it.stackKey}`;
      const members = groups.get(gKey);
      if (!members || members.length < 2) {
        out.push({
          item: it,
          sourceIndex: i,
          stackHead: false,
          stackCount: 0,
          stackChild: false,
          stackKey: null,
        });
        continue;
      }
      if (emittedGroups.has(gKey)) continue;
      emittedGroups.add(gKey);
      const sorted = [...members].sort(
        (a, b) =>
          (b.item.stackRank ?? 0) - (a.item.stackRank ?? 0) ||
          b.item.modifiedAt - a.item.modifiedAt ||
          b.item.id - a.item.id,
      );
      const head = sorted[0];
      out.push({
        item: head.item,
        sourceIndex: head.sourceIndex,
        stackHead: true,
        stackCount: sorted.length,
        stackChild: false,
        stackKey: gKey,
      });
      if (expandedStacks.has(gKey)) {
        for (let j = 1; j < sorted.length; j++) {
          out.push({
            item: sorted[j].item,
            sourceIndex: sorted[j].sourceIndex,
            stackHead: false,
            stackCount: 0,
            stackChild: true,
            stackKey: gKey,
          });
        }
      }
    }
    return out;
  });

  let rowHeight = $derived(
    density === "compact" ? COMPACT_ROW_HEIGHT : COMFORTABLE_ROW_HEIGHT,
  );
  let rowStride = $derived(rowHeight + ROW_GAP);
  let selectedIdSet = $derived(new Set(selectedIds ?? []));

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(480);

  let isVirtualized = $derived(flattened.length > VIRTUAL_THRESHOLD);
  let totalHeight = $derived(
    flattened.length === 0 ? 0 : flattened.length * rowStride - ROW_GAP,
  );

  let startIndex = $derived(
    isVirtualized
      ? Math.max(0, Math.floor(scrollTop / rowStride) - OVERSCAN)
      : 0,
  );
  let endIndex = $derived(
    isVirtualized
      ? Math.min(
          flattened.length,
          Math.ceil((scrollTop + viewportHeight) / rowStride) + OVERSCAN,
        )
      : flattened.length,
  );
  let visibleSlice = $derived(flattened.slice(startIndex, endIndex));

  $effect(() => {
    const el = viewportEl;
    if (!el) return;
    viewportHeight = el.clientHeight || 480;
    const ro = new ResizeObserver(() => {
      viewportHeight = el.clientHeight || 480;
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    const idx = selectedIndex;
    const el = viewportEl;
    if (!el || idx < 0 || idx >= items.length || sweepActive) return;
    const flatPos = flattened.findIndex((f) => f.sourceIndex === idx);
    if (flatPos < 0) return;
    const top = flatPos * rowStride;
    const bottom = top + rowHeight;
    if (top < el.scrollTop) {
      el.scrollTop = top;
    } else if (bottom > el.scrollTop + el.clientHeight) {
      el.scrollTop = bottom - el.clientHeight;
    }
  });

  function displayTitle(item: FileRow): string {
    return formatDisplayFileName(item.fileName, item.relPath, item.projectName);
  }

  function formatFolderLabel(item: FileRow): string {
    const parts = splitRelPathParts(item.relPath);
    if (isNestedSpecialFile(item.fileName, item.relPath)) {
      return inProjectView ? "" : item.projectName;
    }
    if (parts.length <= 1) {
      return inProjectView ? "" : item.projectName;
    }
    return formatParentFolder(item.relPath, inProjectView ? "" : item.projectName);
  }

  function formatSubtitle(item: FileRow): string {
    const parts: string[] = [];
    const folder = formatFolderLabel(item);
    if (folder) parts.push(folder);
    if (item.provenance?.agent) parts.push(item.provenance.agent);
    const preview = item.previewText?.trim() ?? "";
    if (preview) parts.push(preview);
    return parts.join(" · ");
  }

  function formatDiffCount(item: FileRow): string {
    if (item.diffAdded > 0 && item.diffRemoved > 0) {
      return `+${item.diffAdded} -${item.diffRemoved}`;
    }
    if (item.diffAdded > 0) return `+${item.diffAdded}`;
    if (item.diffRemoved > 0) return `-${item.diffRemoved}`;
    return "";
  }

  function formatRelativeTime(unixSecs: number): string {
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSecs);
    if (diff < 60) return "now";
    if (diff < 3600) return `${Math.floor(diff / 60)}m`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
    return `${Math.floor(diff / 86400)}d`;
  }

  // Hover card
  let hoverCard = $state<HoverCardData | null>(null);
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;

  function clearHoverCard(): void {
    if (hoverTimer !== null) {
      clearTimeout(hoverTimer);
      hoverTimer = null;
    }
    hoverCard = null;
  }

  function scheduleHoverCard(item: FileRow, target: EventTarget | null): void {
    if (gesture !== null || sweepActive || dragGhost !== null) return;
    if (!(target instanceof HTMLElement)) return;
    if (hoverTimer !== null) clearTimeout(hoverTimer);
    const rect = target.getBoundingClientRect();
    hoverTimer = setTimeout(() => {
      hoverTimer = null;
      if (gesture !== null || sweepActive || dragGhost !== null) return;
      hoverCard = {
        fileName: item.fileName,
        relPath: item.relPath,
        projectName: item.projectName,
        status: item.status,
        modifiedAt: item.modifiedAt,
        size: item.size,
        diffAdded: item.diffAdded,
        diffRemoved: item.diffRemoved,
        triageLevel: effectiveTriage(item),
        triageReason: item.triageReason,
        tags: item.tags,
        agent: item.provenance?.agent ?? null,
        branch: item.provenance?.gitBranch ?? null,
        preview: item.previewText ?? null,
        anchorRect: rect,
      };
    }, 220);
  }

  // Pointer-based direct drag-to-open & hold-to-sweep blue multi-select
  interface GestureState {
    pointerId: number;
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    startItem: FileRow | null;
    startIndex: number;
    mode: "pending" | "drag" | "sweep";
    dragIds: number[];
    dragLabel: string;
    sweepIds: Set<number>;
    sweepAnchorContentY: number;
    lastSweptItem: FileRow | null;
    lastSweptIndex: number;
  }

  let gesture: GestureState | null = null;
  let holdTimer: ReturnType<typeof setTimeout> | null = null;
  let autoScrollRaf: number | null = null;
  let suppressClickUntil = 0;
  let windowListenersAttached = false;

  let sweepActive = $state(false);
  let sweepIdSet = $state<Set<number>>(new Set());
  let sweepBox = $state<{ left: number; top: number; width: number; height: number } | null>(null);
  let dragGhost = $state<{ x: number; y: number; label: string; count: number; overReader: boolean } | null>(null);

  function isPointOverReader(clientX: number, clientY: number): boolean {
    const reader = document.querySelector<HTMLElement>(".col-reader");
    if (!reader) return false;
    const rect = reader.getBoundingClientRect();
    return (
      clientX >= rect.left &&
      clientX <= rect.right &&
      clientY >= rect.top &&
      clientY <= rect.bottom
    );
  }

  function makeDragLabel(ids: number[]): string {
    if (ids.length === 1) {
      const row = items.find((it) => it.id === ids[0]);
      return row ? displayTitle(row) : "1 file";
    }
    return `${ids.length} files`;
  }

  function orderedIdsFromSet(idSet: Set<number>): number[] {
    const out: number[] = [];
    for (const it of items) {
      if (idSet.has(it.id)) out.push(it.id);
    }
    return out;
  }

  function updateSweepHitTest(g: GestureState, clientX: number, clientY: number): void {
    const vp = viewportEl;
    if (!vp) return;
    const vpRect = vp.getBoundingClientRect();
    const anchorViewY = vpRect.top + (g.sweepAnchorContentY - vp.scrollTop);
    const clampedCurrY = Math.max(vpRect.top, Math.min(vpRect.bottom, clientY));
    const minY = Math.min(anchorViewY, clampedCurrY);
    const maxY = Math.max(anchorViewY, clampedCurrY);

    const left = vpRect.left + 6;
    const width = Math.max(0, vpRect.width - 12);
    sweepBox = {
      left,
      top: minY,
      width,
      height: Math.max(6, maxY - minY),
    };

    const next = new Set<number>(g.sweepIds);
    // Recompute range cleanly from rows intersecting the blue marker band.
    next.clear();
    if (g.startItem) {
      next.add(g.startItem.id);
      g.lastSweptItem = g.startItem;
      g.lastSweptIndex = g.startIndex;
    }

    const rowEls = vp.querySelectorAll<HTMLElement>(".file-row[data-file-id]");
    for (const el of rowEls) {
      const r = el.getBoundingClientRect();
      if (r.bottom >= minY && r.top <= maxY) {
        const fid = Number(el.dataset.fileId);
        if (!Number.isFinite(fid)) continue;
        next.add(fid);
        const srcIdx = items.findIndex((it) => it.id === fid);
        if (srcIdx >= 0) {
          g.lastSweptItem = items[srcIdx];
          g.lastSweptIndex = srcIdx;
        }
      }
    }

    // Also include virtualized rows between anchor content Y and current content Y.
    if (isVirtualized) {
      const currContentY = clientY - vpRect.top + vp.scrollTop;
      const y0 = Math.min(g.sweepAnchorContentY, currContentY);
      const y1 = Math.max(g.sweepAnchorContentY, currContentY);
      const i0 = Math.max(0, Math.floor(y0 / rowStride));
      const i1 = Math.min(flattened.length - 1, Math.floor(y1 / rowStride));
      for (let i = i0; i <= i1; i++) {
        const fl = flattened[i];
        next.add(fl.item.id);
        g.lastSweptItem = fl.item;
        g.lastSweptIndex = fl.sourceIndex;
      }
    }

    g.sweepIds = next;
    sweepIdSet = next;
    const ordered = orderedIdsFromSet(next);
    if (ordered.length > 0) {
      onSelectionChange?.(ordered, g.lastSweptIndex >= 0 ? g.lastSweptIndex : g.startIndex);
    }

    const overReader = isPointOverReader(clientX, clientY);
    if (overReader && ordered.length > 0) {
      dragGhost = {
        x: clientX,
        y: clientY,
        label: makeDragLabel(ordered),
        count: ordered.length,
        overReader: true,
      };
      onDragStateChange?.({ active: true, count: ordered.length, overReader: true });
    } else {
      dragGhost = null;
      onDragStateChange?.({ active: false, count: 0, overReader: false });
    }
  }

  function stepAutoScroll(): void {
    const g = gesture;
    const vp = viewportEl;
    if (!g || g.mode !== "sweep" || !vp) {
      autoScrollRaf = null;
      return;
    }
    const vpRect = vp.getBoundingClientRect();
    let delta = 0;
    if (g.lastY < vpRect.top + AUTOSCROLL_EDGE_PX && vp.scrollTop > 0) {
      delta = -AUTOSCROLL_STEP_PX;
    } else if (
      g.lastY > vpRect.bottom - AUTOSCROLL_EDGE_PX &&
      vp.scrollTop + vp.clientHeight < vp.scrollHeight
    ) {
      delta = AUTOSCROLL_STEP_PX;
    }
    if (delta !== 0) {
      vp.scrollTop += delta;
      scrollTop = vp.scrollTop;
      updateSweepHitTest(g, g.lastX, g.lastY);
    }
    autoScrollRaf = requestAnimationFrame(stepAutoScroll);
  }

  function clearHoldTimer(): void {
    if (holdTimer !== null) {
      clearTimeout(holdTimer);
      holdTimer = null;
    }
  }

  function stopAutoScroll(): void {
    if (autoScrollRaf !== null) {
      cancelAnimationFrame(autoScrollRaf);
      autoScrollRaf = null;
    }
  }

  function detachWindowListeners(): void {
    if (!windowListenersAttached || typeof window === "undefined") return;
    windowListenersAttached = false;
    window.removeEventListener("pointermove", onWindowPointerMove);
    window.removeEventListener("pointerup", onWindowPointerUp);
    window.removeEventListener("pointercancel", onWindowPointerCancel);
    window.removeEventListener("keydown", onWindowKeyDown, true);
  }

  function resetGesture(): void {
    clearHoldTimer();
    stopAutoScroll();
    detachWindowListeners();
    gesture = null;
    sweepActive = false;
    sweepIdSet = new Set();
    sweepBox = null;
    dragGhost = null;
    onDragStateChange?.({ active: false, count: 0, overReader: false });
  }

  function enterSweepMode(g: GestureState): void {
    const vp = viewportEl;
    if (!vp) return;
    clearHoverCard();
    if (typeof window !== "undefined") {
      window.getSelection()?.removeAllRanges();
    }
    g.mode = "sweep";
    sweepActive = true;
    if (g.startItem) {
      g.sweepIds = new Set([g.startItem.id]);
      sweepIdSet = new Set([g.startItem.id]);
      onSelectionChange?.([g.startItem.id], g.startIndex);
    }
    updateSweepHitTest(g, g.lastX, g.lastY);
    if (autoScrollRaf === null && typeof requestAnimationFrame === "function") {
      autoScrollRaf = requestAnimationFrame(stepAutoScroll);
    }
  }

  function onWindowPointerMove(event: PointerEvent): void {
    const g = gesture;
    if (!g || event.pointerId !== g.pointerId) return;
    g.lastX = event.clientX;
    g.lastY = event.clientY;

    if (g.mode === "pending") {
      const dist = Math.hypot(event.clientX - g.startX, event.clientY - g.startY);
      if (dist < DRAG_THRESHOLD_PX) return;
      clearHoldTimer();
      clearHoverCard();

      if (!g.startItem) {
        enterSweepMode(g);
        return;
      }

      g.mode = "drag";
      if (typeof window !== "undefined") {
        window.getSelection()?.removeAllRanges();
      }
      const overReader = isPointOverReader(event.clientX, event.clientY);
      dragGhost = {
        x: event.clientX,
        y: event.clientY,
        label: g.dragLabel,
        count: g.dragIds.length,
        overReader,
      };
      onDragStateChange?.({ active: true, count: g.dragIds.length, overReader });
      return;
    }

    if (g.mode === "drag") {
      event.preventDefault();
      const overReader = isPointOverReader(event.clientX, event.clientY);
      dragGhost = {
        x: event.clientX,
        y: event.clientY,
        label: g.dragLabel,
        count: g.dragIds.length,
        overReader,
      };
      onDragStateChange?.({ active: true, count: g.dragIds.length, overReader });
      return;
    }

    if (g.mode === "sweep") {
      event.preventDefault();
      updateSweepHitTest(g, event.clientX, event.clientY);
    }
  }

  function onWindowPointerUp(event: PointerEvent): void {
    const g = gesture;
    if (!g || event.pointerId !== g.pointerId) return;
    const mode = g.mode;
    const overReader = isPointOverReader(event.clientX, event.clientY);
    const dragIds = [...g.dragIds];
    const sweepIdsOrdered = orderedIdsFromSet(g.sweepIds);
    const menuIndex = g.lastSweptIndex >= 0 ? g.lastSweptIndex : g.startIndex;

    resetGesture();

    if (mode === "drag") {
      suppressClickUntil = performance.now() + 260;
      if (overReader && dragIds.length > 0) {
        onDropOpenFiles?.(dragIds);
      }
      return;
    }

    if (mode === "sweep") {
      suppressClickUntil = performance.now() + 260;
      if (sweepIdsOrdered.length === 0) return;
      onSelectionChange?.(sweepIdsOrdered, menuIndex);
      onSelect(menuIndex);

      if (overReader) {
        onDropOpenFiles?.(sweepIdsOrdered);
      }
      // Keep the selected files highlighted without popping the context menu automatically;
      // users can either drag them straight into the reader or right-click when ready.
    }
  }

  function onWindowPointerCancel(event: PointerEvent): void {
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    suppressClickUntil = performance.now() + 200;
    resetGesture();
  }

  function onWindowKeyDown(event: KeyboardEvent): void {
    if (event.key === "Escape" && gesture !== null) {
      event.preventDefault();
      event.stopPropagation();
      suppressClickUntil = performance.now() + 200;
      resetGesture();
    }
  }

  function attachWindowListeners(): void {
    if (windowListenersAttached || typeof window === "undefined") return;
    windowListenersAttached = true;
    window.addEventListener("pointermove", onWindowPointerMove);
    window.addEventListener("pointerup", onWindowPointerUp);
    window.addEventListener("pointercancel", onWindowPointerCancel);
    window.addEventListener("keydown", onWindowKeyDown, true);
  }

  function beginRowPointerDown(
    item: FileRow,
    idx: number,
    event: PointerEvent,
  ): void {
    clearHoverCard();
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (target?.closest(".stack-chevron, .diff-chip-btn")) return;
    const vp = viewportEl;
    if (!vp) return;

    const dragIds =
      selectedIdSet.has(item.id) && selectedIds && selectedIds.length > 0
        ? items.filter((it) => selectedIdSet.has(it.id)).map((it) => it.id)
        : [item.id];
    const vpRect = vp.getBoundingClientRect();
    const g: GestureState = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      startItem: item,
      startIndex: idx,
      mode: "pending",
      dragIds,
      dragLabel: makeDragLabel(dragIds),
      sweepIds: new Set(),
      sweepAnchorContentY: event.clientY - vpRect.top + vp.scrollTop,
      lastSweptItem: item,
      lastSweptIndex: idx,
    };
    gesture = g;
    attachWindowListeners();

    clearHoldTimer();
    holdTimer = setTimeout(() => {
      holdTimer = null;
      if (gesture === g && g.mode === "pending") {
        enterSweepMode(g);
      }
    }, HOLD_SELECT_DELAY_MS);
  }

  function beginViewportPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (target?.closest(".file-row")) return;
    const vp = viewportEl;
    if (!vp) return;
    clearHoverCard();
    const vpRect = vp.getBoundingClientRect();
    const g: GestureState = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      lastX: event.clientX,
      lastY: event.clientY,
      startItem: null,
      startIndex: 0,
      mode: "pending",
      dragIds: [],
      dragLabel: "",
      sweepIds: new Set(),
      sweepAnchorContentY: event.clientY - vpRect.top + vp.scrollTop,
      lastSweptItem: null,
      lastSweptIndex: -1,
    };
    gesture = g;
    attachWindowListeners();
  }

  function handleScroll(event: Event): void {
    clearHoverCard();
    const target = event.currentTarget as HTMLDivElement;
    scrollTop = target.scrollTop;
  }

  $effect(() => {
    return () => {
      clearHoverCard();
      resetGesture();
    };
  });

  function isRowSelected(item: FileRow, idx: number): boolean {
    if (sweepActive) {
      return sweepIdSet.has(item.id);
    }
    if (selectedIds !== undefined) {
      return selectedIdSet.has(item.id);
    }
    return idx === selectedIndex || item.id === activeFileId;
  }

  function handleRowClick(item: FileRow, idx: number, event: MouseEvent): void {
    if (performance.now() < suppressClickUntil) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.metaKey || event.ctrlKey) {
      const current = selectedIds ? [...selectedIds] : [];
      const next = selectedIdSet.has(item.id)
        ? current.filter((id) => id !== item.id)
        : [...current, item.id];
      onSelectionChange?.(next, idx);
      onSelect(idx);
      return;
    }
    if (event.shiftKey && items.length > 0) {
      const rawAnchor = selectionAnchorIndex ?? selectedIndex;
      const anchor = Math.max(0, Math.min(items.length - 1, rawAnchor));
      const lo = Math.min(anchor, idx);
      const hi = Math.max(anchor, idx);
      const rangeIds = items.slice(lo, hi + 1).map((row) => row.id);
      onSelectionChange?.(rangeIds, anchor);
      onSelect(idx);
      return;
    }
    onSelectionChange?.([item.id], idx);
    onSelect(idx);
    onOpen(item.id, idx);
  }

  function handleRowContextMenu(
    item: FileRow,
    idx: number,
    event: MouseEvent,
  ): void {
    if (!onRowContextMenu) return;
    event.preventDefault();
    event.stopPropagation();
    if (!selectedIdSet.has(item.id)) {
      onSelectionChange?.([item.id], idx);
      onSelect(idx);
    }
    onRowContextMenu(item, idx, event);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class={["file-list-viewport", { "is-sweeping": sweepActive, "is-dragging": dragGhost !== null }]}
  role="listbox"
  aria-label="Markdown files"
  aria-multiselectable={onSelectionChange !== undefined ? true : undefined}
  tabindex="-1"
  bind:this={viewportEl}
  onscroll={handleScroll}
  onpointerdown={beginViewportPointerDown}
  onselectstart={(e) => e.preventDefault()}
>
  <div
    class="file-list-inner"
    style:height={isVirtualized ? `${totalHeight}px` : undefined}
  >
    <div
      class="file-list-window"
      style:transform={isVirtualized
        ? `translateY(${startIndex * rowStride}px)`
        : undefined}
    >
      {#each visibleSlice as row (row.item.id)}
        <div
          role="option"
          aria-selected={isRowSelected(row.item, row.sourceIndex)}
          tabindex="-1"
          data-file-id={row.item.id}
          class={[
            "file-row",
            {
              selected: isRowSelected(row.item, row.sourceIndex),
              "sweep-selected": sweepActive && sweepIdSet.has(row.item.id),
              compact: density === "compact",
              "stack-child": row.stackChild,
            },
          ]}
          style:height={`${rowHeight}px`}
          oncontextmenu={(e) => {
            clearHoverCard();
            handleRowContextMenu(row.item, row.sourceIndex, e);
          }}
          onpointerenter={(e) => scheduleHoverCard(row.item, e.currentTarget)}
          onpointerleave={clearHoverCard}
          onpointerdown={(e) => beginRowPointerDown(row.item, row.sourceIndex, e)}
        >
          {#if row.stackHead && row.stackKey}
            <button
              type="button"
              class="stack-chevron"
              aria-label={expandedStacks.has(row.stackKey) ? "Collapse versions" : "Expand versions"}
              aria-expanded={expandedStacks.has(row.stackKey)}
              onclick={(e) => {
                e.stopPropagation();
                toggleStack(row.stackKey!);
              }}
            >
              {#if expandedStacks.has(row.stackKey)}
                <ChevronDown size={13} strokeWidth={1.75} />
              {:else}
                <ChevronRight size={13} strokeWidth={1.75} />
              {/if}
            </button>
          {/if}

          <button
            type="button"
            class="file-row-hit"
            onclick={(e) => handleRowClick(row.item, row.sourceIndex, e)}
          >
            <span class="dot-slot">
              {#if row.item.status === "unread"}
                <span class="unread-dot" aria-label="Unread"></span>
              {:else if row.item.status === "changed"}
                <span class="unread-dot changed-dot" aria-label="Changed"></span>
              {/if}
            </span>

            <span class="file-row-main">
              <span class="file-row-top">
                {#if row.item.pinned}
                  <span class="pin-mark" aria-label="Pinned" title="Pinned">
                    <Pin size={11} strokeWidth={2} />
                  </span>
                {/if}
                <span
                  class={[
                    "file-row-name",
                    { bold: row.item.status !== "read" },
                  ]}
                >
                  {displayTitle(row.item)}
                </span>
                {#if row.stackHead}
                  <span class="stack-count-badge" title={`${row.stackCount} related versions`}>
                    {row.stackCount}
                  </span>
                {/if}
                {#if row.item.status === "changed" && formatDiffCount(row.item)}
                  <span
                    class="row-diff-count"
                    aria-label={`Changes ${formatDiffCount(row.item)}`}
                  >
                    {formatDiffCount(row.item)}
                  </span>
                {/if}
                <span class="file-row-time">
                  {formatRelativeTime(row.item.modifiedAt)}
                </span>
              </span>
              {#if density !== "compact"}
                <span class="file-row-sub">{formatSubtitle(row.item)}</span>
                {#if effectiveTriage(row.item) === "decision" || (row.item.tags && row.item.tags.length > 0)}
                  <span class="file-row-meta-row">
                    {#if effectiveTriage(row.item) === "decision"}
                      <span
                        class="triage-badge"
                        title={row.item.triageReason ?? "Needs your decision"}
                      >
                        Decision
                      </span>
                    {/if}
                    {#if row.item.tags && row.item.tags.length > 0}
                      <span class="inline-tags">
                        {#each row.item.tags.slice(0, 3) as tg (tg)}
                          <span class="mini-tag">#{tg}</span>
                        {/each}
                        {#if row.item.tags.length > 3}
                          <span class="mini-tag">+{row.item.tags.length - 3}</span>
                        {/if}
                      </span>
                    {/if}
                  </span>
                {/if}
              {/if}
            </span>
          </button>

          {#if row.item.status === "changed" && density !== "compact"}
            <button
              type="button"
              class="diff-chip-btn"
              aria-label="Show changes"
              data-tooltip
              onclick={(e) => {
                e.stopPropagation();
                onSelect(row.sourceIndex);
                if (onOpenDiff) {
                  onOpenDiff(row.item.id, row.sourceIndex);
                } else {
                  onOpen(row.item.id, row.sourceIndex);
                }
              }}
            >
              <FileDiff size={14} strokeWidth={1.75} />
            </button>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

{#if sweepBox}
  <div
    class="sweep-marquee"
    aria-hidden="true"
    style:left={`${sweepBox.left}px`}
    style:top={`${sweepBox.top}px`}
    style:width={`${sweepBox.width}px`}
    style:height={`${sweepBox.height}px`}
  ></div>
{/if}

{#if dragGhost}
  <div
    class={["file-drag-ghost", { "over-reader": dragGhost.overReader }]}
    aria-hidden="true"
    style:left={`${dragGhost.x + 14}px`}
    style:top={`${dragGhost.y - 16}px`}
  >
    {#if dragGhost.count > 1}
      <Files size={14} strokeWidth={1.75} />
    {:else}
      <FileText size={14} strokeWidth={1.75} />
    {/if}
    <span>{dragGhost.label}</span>
    {#if dragGhost.overReader}
      <span class="ghost-hint">
        {dragGhost.count > 1 ? "Split" : "Open"}
      </span>
    {/if}
  </div>
{/if}

<FileHoverCard data={hoverCard} />

<style>
  .file-list-viewport {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }

  .file-list-viewport :global(*) {
    user-select: none;
    -webkit-user-select: none;
  }

  .file-list-inner {
    position: relative;
    width: 100%;
  }

  .file-list-window {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .file-row {
    width: 100%;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 4px;
    padding-right: 4px;
    flex-shrink: 0;
  }

  .file-row.selected {
    background: var(--selected);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--line) 85%, var(--muted) 25%);
  }

  .file-row.sweep-selected {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    box-shadow: inset 3px 0 0 var(--accent);
  }

  .sweep-marquee {
    position: fixed;
    z-index: 88;
    pointer-events: none;
    border-radius: 6px;
    border: 1.5px solid var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .file-drag-ghost {
    position: fixed;
    z-index: 95;
    pointer-events: none;
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: var(--sidebar);
    color: var(--text);
    box-shadow: 0 10px 24px rgba(0, 0, 0, 0.28);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .file-drag-ghost.over-reader {
    border-color: var(--accent);
    box-shadow:
      0 10px 24px rgba(0, 0, 0, 0.32),
      0 0 0 2px color-mix(in srgb, var(--accent) 30%, transparent);
  }

  .ghost-hint {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
    padding-left: 4px;
    border-left: 1px solid var(--line);
  }

  .file-row-hit {
    appearance: none;
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    background: transparent;
    color: var(--text);
    border-radius: 6px;
    padding: 7px 4px 7px 8px;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    font-family: var(--ui-font);
  }

  .file-row.compact .file-row-hit {
    padding: 4px 4px 4px 8px;
    align-items: center;
  }

  .file-row-meta-row {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
  }

  .row-diff-count {
    font-family: var(--mono-font);
    font-size: 11px;
    line-height: 16px;
    color: var(--muted);
    white-space: nowrap;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .diff-chip-btn {
    appearance: none;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--muted);
    border-radius: 6px;
    width: 26px;
    height: 26px;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .diff-chip-btn:hover {
    color: var(--text);
    background: var(--sidebar);
  }

  .dot-slot {
    width: 6px;
    height: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .unread-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }

  .changed-dot {
    background: transparent;
    border: 1.5px solid var(--accent);
  }

  .file-row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .file-row-top {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
  }

  .file-row-name {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    line-height: 16px;
    font-weight: 400;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .file-row-name.bold {
    font-weight: 600;
  }

  .file-row-time {
    font-size: 11px;
    line-height: 16px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .file-row-sub {
    font-size: 12px;
    line-height: 14px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .file-row.stack-child {
    padding-left: 16px;
    position: relative;
  }

  .file-row.stack-child::before {
    content: "";
    position: absolute;
    left: 11px;
    top: 0;
    bottom: 0;
    width: 1px;
    background: var(--line);
  }

  .stack-chevron {
    appearance: none;
    width: 18px;
    height: 24px;
    padding: 0;
    margin-left: 2px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .stack-chevron:hover {
    background: var(--sidebar);
    color: var(--text);
  }

  .stack-count-badge {
    font-size: 10px;
    font-weight: 600;
    line-height: 14px;
    padding: 0 5px;
    border: 1px solid var(--line);
    border-radius: 4px;
    color: var(--muted);
    background: var(--reader);
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .pin-mark {
    display: inline-flex;
    align-items: center;
    color: var(--accent);
    flex-shrink: 0;
  }

  .triage-badge {
    font-size: 10px;
    font-weight: 600;
    line-height: 14px;
    padding: 0 5px;
    border-radius: 4px;
    background: color-mix(in srgb, #e67e22 18%, transparent);
    color: #c76b14;
    flex-shrink: 0;
  }

  :global(:root[data-theme="dark"]) .triage-badge {
    color: #f5b067;
  }

  .inline-tags {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .mini-tag {
    font-size: 10px;
    line-height: 14px;
    padding: 0 4px;
    border-radius: 4px;
    border: 1px solid var(--line);
    color: var(--muted);
    white-space: nowrap;
  }
</style>
