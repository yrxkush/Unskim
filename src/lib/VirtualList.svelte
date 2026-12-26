<script lang="ts">
  import type { FileRow } from "$lib/types";

  const VIRTUAL_THRESHOLD = 200;
  const ROW_HEIGHT = 52;
  const OVERSCAN = 8;
  const SPECIAL_NAMES = new Set(["skill.md", "readme.md", "index.md"]);

  interface Props {
    items: FileRow[];
    selectedIndex: number;
    activeFileId: number | null;
    onSelect: (index: number) => void;
    onOpen: (fileId: number, index: number) => void;
  }

  let {
    items,
    selectedIndex,
    activeFileId,
    onSelect,
    onOpen,
  }: Props = $props();

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(480);

  let isVirtualized = $derived(items.length > VIRTUAL_THRESHOLD);
  let totalHeight = $derived(items.length * ROW_HEIGHT);

  let startIndex = $derived(
    isVirtualized
      ? Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN)
      : 0,
  );
  let endIndex = $derived(
    isVirtualized
      ? Math.min(
          items.length,
          Math.ceil((scrollTop + viewportHeight) / ROW_HEIGHT) + OVERSCAN,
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
    const top = idx * ROW_HEIGHT;
    const bottom = top + ROW_HEIGHT;
    if (top < el.scrollTop) {
      el.scrollTop = top;
    } else if (bottom > el.scrollTop + el.clientHeight) {
      el.scrollTop = bottom - el.clientHeight;
    }
  });

  function parentFolder(item: FileRow): string {
    const parts = item.relPath.split("/").filter(Boolean);
    if (parts.length <= 1) return item.projectName;
    return parts[parts.length - 2];
  }

  function displayTitle(item: FileRow): string {
    if (SPECIAL_NAMES.has(item.fileName.toLowerCase())) {
      return `${parentFolder(item)} / ${item.fileName}`;
    }
    return item.fileName;
  }

  function formatSubtitle(item: FileRow): string {
    const folder = parentFolder(item);
    if (item.status !== "changed") return folder;
    if (item.diffAdded > 0 && item.diffRemoved > 0) {
      return `${folder} · ${item.diffAdded} new, ${item.diffRemoved} removed`;
    }
    if (item.diffAdded > 0) {
      return `${folder} · ${item.diffAdded} new ${item.diffAdded === 1 ? "line" : "lines"}`;
    }
    if (item.diffRemoved > 0) {
      return `${folder} · ${item.diffRemoved} removed`;
    }
    return folder;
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
</script>

<div
  class="file-list-viewport"
  role="listbox"
  aria-label="Markdown files"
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
        ? `translateY(${startIndex * ROW_HEIGHT}px)`
        : undefined}
    >
      {#each visibleSlice as item, offset (item.id)}
        <button
          type="button"
          role="option"
          aria-selected={startIndex + offset === selectedIndex}
          class={[
            "file-row",
            {
              selected:
                startIndex + offset === selectedIndex ||
                item.id === activeFileId,
            },
          ]}
          style:height={`${ROW_HEIGHT}px`}
          onclick={() => {
            const idx = startIndex + offset;
            onSelect(idx);
            onOpen(item.id, idx);
          }}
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
              <span class="file-row-time">
                {formatRelativeTime(item.modifiedAt)}
              </span>
            </span>
            <span class="file-row-sub">{formatSubtitle(item)}</span>
          </span>
        </button>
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
    appearance: none;
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--text);
    border-radius: 6px;
    padding: 8px 12px 8px 8px;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    font-family: var(--ui-font);
    flex-shrink: 0;
  }

  .file-row.selected {
    background: var(--selected);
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
    justify-content: space-between;
    gap: 8px;
  }

  .file-row-name {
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
