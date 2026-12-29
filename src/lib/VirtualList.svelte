<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import FileDiff from "@lucide/svelte/icons/file-diff";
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
  const OVERSCAN = 8;

  interface FlattenedRow {
    item: FileRow;
    sourceIndex: number;
    stackHead: boolean;
    stackCount: number;
    stackChild: boolean;
    stackKey: string | null;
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
  let selectedIdSet = $derived(new Set(selectedIds ?? []));

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(480);

  let isVirtualized = $derived(flattened.length > VIRTUAL_THRESHOLD);
  let totalHeight = $derived(flattened.length * rowHeight);

  let startIndex = $derived(
    isVirtualized
      ? Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN)
      : 0,
  );
  let endIndex = $derived(
    isVirtualized
      ? Math.min(
          flattened.length,
          Math.ceil((scrollTop + viewportHeight) / rowHeight) + OVERSCAN,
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
    if (!el || idx < 0 || idx >= items.length) return;
    const flatPos = flattened.findIndex((f) => f.sourceIndex === idx);
    if (flatPos < 0) return;
    const top = flatPos * rowHeight;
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
    if (!(target instanceof HTMLElement)) return;
    if (hoverTimer !== null) clearTimeout(hoverTimer);
    const rect = target.getBoundingClientRect();
    hoverTimer = setTimeout(() => {
      hoverTimer = null;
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

  function handleScroll(event: Event): void {
    clearHoverCard();
    const target = event.currentTarget as HTMLDivElement;
    scrollTop = target.scrollTop;
  }

  $effect(() => {
    return () => clearHoverCard();
  });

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
          onpointerdown={clearHoverCard}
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

<FileHoverCard data={hoverCard} />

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
