<script lang="ts">
  import type { FileRow } from "$lib/types";

  const VIRTUAL_THRESHOLD = 200;
  const ROW_HEIGHT = 50;
  const OVERSCAN = 8;

  interface Props {
    items: FileRow[];
    selectedIndex: number;
    activeFileId: number | null;
    showProjectName: boolean;
    onSelect: (index: number) => void;
    onOpen: (fileId: number, index: number) => void;
  }

  let {
    items,
    selectedIndex,
    activeFileId,
    showProjectName,
    onSelect,
    onOpen,
  }: Props = $props();

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(420);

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
    viewportHeight = el.clientHeight || 420;
    const ro = new ResizeObserver(() => {
      viewportHeight = el.clientHeight || 420;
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
              selected: startIndex + offset === selectedIndex,
              active: item.id === activeFileId,
            },
          ]}
          style:height={`${ROW_HEIGHT}px`}
          onclick={() => {
            const idx = startIndex + offset;
            onSelect(idx);
            onOpen(item.id, idx);
          }}
        >
          <span
            class={[
              "status-glyph",
              {
                unread: item.status === "unread",
                changed: item.status === "changed",
              },
            ]}
            aria-label={item.status}
          >
            {#if item.status === "unread"}
              &#9679;
            {:else if item.status === "changed"}
              ~
            {/if}
          </span>

          <span class="file-row-main">
            <span class="file-row-top">
              <span class="file-row-name">{item.fileName}</span>
              <span class="file-row-time">{formatRelativeTime(item.modifiedAt)}</span>
            </span>
            <span class="file-row-sub">
              {showProjectName ? `${item.projectName} · ${item.relPath}` : item.relPath}
            </span>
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
    padding: 4px 8px 8px;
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
    position: relative;
    width: 100%;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text);
    border-radius: 10px;
    padding: 6px 9px 6px 11px;
    display: flex;
    align-items: flex-start;
    gap: 7px;
    text-align: left;
    cursor: pointer;
    font-family: var(--ui-font);
    flex-shrink: 0;
  }

  .file-row:hover {
    background: var(--glass-control);
  }

  .file-row.active {
    background: var(--glass-control-hover);
    border-color: var(--glass-border);
  }

  .file-row.selected {
    background: color-mix(in srgb, var(--accent) 13%, var(--glass-control-hover));
    border-color: color-mix(in srgb, var(--accent) 42%, var(--glass-border));
  }

  .file-row.selected::before {
    content: "";
    position: absolute;
    left: 2px;
    top: 10px;
    bottom: 10px;
    width: 3px;
    border-radius: 3px;
    background: var(--accent);
  }

  .status-glyph {
    width: 12px;
    flex-shrink: 0;
    text-align: center;
    font-size: 10px;
    line-height: 18px;
    color: var(--muted);
  }

  .status-glyph.unread {
    color: var(--accent);
    font-size: 8px;
  }

  .status-glyph.changed {
    color: var(--accent);
    font-weight: 700;
    font-size: 14px;
    line-height: 17px;
  }

  .file-row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .file-row-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }

  .file-row-name {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .file-row-time {
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .file-row-sub {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
