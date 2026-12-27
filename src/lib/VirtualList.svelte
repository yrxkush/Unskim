<script lang="ts">
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import {
    formatDisplayFileName,
    formatParentFolder,
    isNestedSpecialFile,
    splitRelPathParts,
  } from "$lib/fileLabels";
  import type { FileRow, RowDensity } from "$lib/types";

  const VIRTUAL_THRESHOLD = 200;
  const COMFORTABLE_ROW_HEIGHT = 52;
  const COMPACT_ROW_HEIGHT = 32;
  const OVERSCAN = 8;

  interface Props {
    items: FileRow[];
    selectedIndex: number;
    activeFileId: number | null;
    selectedIds?: number[];
    selectionAnchorIndex?: number | null;
    density?: RowDensity;
    inProjectView?: boolean;
    onSelect: (index: number) => void;
    onOpen: (fileId: number, index: number) => void;
    onOpenDiff?: (fileId: number, index: number) => void;
    onSelectionChange?: (ids: number[], anchorIndex: number) => void;
    onRowContextMenu?: (item: FileRow, index: number, event: MouseEvent) => void;
  }

  let {
    items,
    selectedIndex,
    activeFileId,
    selectedIds,
    selectionAnchorIndex = null,
    density = "comfortable",
    inProjectView = false,
    onSelect,
    onOpen,
    onOpenDiff,
    onSelectionChange,
    onRowContextMenu,
  }: Props = $props();

  let rowHeight = $derived(
    density === "compact" ? COMPACT_ROW_HEIGHT : COMFORTABLE_ROW_HEIGHT,
  );
  let selectedIdSet = $derived(new Set(selectedIds ?? []));

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(480);

  let isVirtualized = $derived(items.length > VIRTUAL_THRESHOLD);
  let totalHeight = $derived(items.length * rowHeight);

  let startIndex = $derived(
    isVirtualized
      ? Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN)
      : 0,
  );
  let endIndex = $derived(
    isVirtualized
      ? Math.min(
          items.length,
          Math.ceil((scrollTop + viewportHeight) / rowHeight) + OVERSCAN,
        )
      : items.length,
  );
  let visibleSlice = $derived(items.slice(startIndex, endIndex));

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
    if (!el || idx < 0 || idx >= items.length) return;
    const top = idx * rowHeight;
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
    const folder = formatFolderLabel(item);
    const preview = item.previewText?.trim() ?? "";
    if (folder && preview) return `${folder} · ${preview}`;
    return folder || preview;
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

  function handleScroll(event: Event): void {
    const target = event.currentTarget as HTMLDivElement;
    scrollTop = target.scrollTop;
  }

  function isRowSelected(item: FileRow, idx: number): boolean {
    if (selectedIds !== undefined) {
      return selectedIdSet.has(item.id);
    }
    return idx === selectedIndex || item.id === activeFileId;
  }

  function handleRowClick(item: FileRow, idx: number, event: MouseEvent): void {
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

<div
  class="file-list-viewport"
  role="listbox"
  aria-label="Markdown files"
  aria-multiselectable={onSelectionChange !== undefined ? true : undefined}
  tabindex="-1"
  bind:this={viewportEl}
  onscroll={handleScroll}
>
  <div
    class="file-list-inner"
    style:height={isVirtualized ? `${totalHeight}px` : undefined}
  >
    <div
      class="file-list-window"
      style:transform={isVirtualized
        ? `translateY(${startIndex * rowHeight}px)`
        : undefined}
    >
      {#each visibleSlice as item, offset (item.id)}
        <div
          role="option"
          aria-selected={isRowSelected(item, startIndex + offset)}
          tabindex="-1"
          data-file-id={item.id}
          class={[
            "file-row",
            {
              selected: isRowSelected(item, startIndex + offset),
              compact: density === "compact",
            },
          ]}
          style:height={`${rowHeight}px`}
          oncontextmenu={(e) =>
            handleRowContextMenu(item, startIndex + offset, e)}
        >
          <button
            type="button"
            class="file-row-hit"
            onclick={(e) => handleRowClick(item, startIndex + offset, e)}
          >
            <span class="dot-slot">
              {#if item.status === "unread"}
                <span class="unread-dot" aria-label="Unread"></span>
              {:else if item.status === "changed"}
                <span class="unread-dot changed-dot" aria-label="Changed"></span>
              {/if}
            </span>

            <span class="file-row-main">
              <span class="file-row-top">
                <span
                  class={[
                    "file-row-name",
                    { bold: item.status !== "read" },
                  ]}
                >
                  {displayTitle(item)}
                </span>
                {#if item.status === "changed" && formatDiffCount(item)}
                  <span
                    class="row-diff-count"
                    aria-label={`Changes ${formatDiffCount(item)}`}
                  >
                    {formatDiffCount(item)}
                  </span>
                {/if}
                <span class="file-row-time">
                  {formatRelativeTime(item.modifiedAt)}
                </span>
              </span>
              {#if density !== "compact"}
                <span class="file-row-sub-row">
                  <span class="file-row-sub">{formatSubtitle(item)}</span>
                </span>
              {/if}
            </span>
          </button>

          {#if item.status === "changed" && density !== "compact"}
            <button
              type="button"
              class="diff-chip-btn"
              aria-label="Show changes"
              data-tooltip
              onclick={(e) => {
                e.stopPropagation();
                const idx = startIndex + offset;
                onSelect(idx);
                if (onOpenDiff) {
                  onOpenDiff(item.id, idx);
                } else {
                  onOpen(item.id, idx);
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

<style>
  .file-list-viewport {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px;
  }

  .file-list-inner {
    position: relative;
    width: 100%;
  }

  .file-list-window {
    display: flex;
    flex-direction: column;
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
    padding: 8px 4px 8px 8px;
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

  .file-row-sub-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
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
    gap: 4px;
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
  }
</style>
