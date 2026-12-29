<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FileHoverCard, { type HoverCardData } from "$lib/FileHoverCard.svelte";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import type { TimelineEntry, TimelineVersion } from "$lib/types";

  interface Props {
    entries: TimelineEntry[];
    selectedFileId?: number | null;
    translucent?: boolean;
    onOpenFile: (fileId: number) => void;
    onOpenVersionCompare: (
      fileId: number,
      prevVersionId: number | null,
      versionId: number,
    ) => void;
    onMarkReviewed: (fileId: number) => void;
    onMarkAllReviewed: () => void;
  }

  let {
    entries,
    selectedFileId = null,
    translucent = false,
    onOpenFile,
    onOpenVersionCompare,
    onMarkReviewed,
    onMarkAllReviewed,
  }: Props = $props();

  let hoverCard = $state<HoverCardData | null>(null);
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;

  function clearHoverCard(): void {
    if (hoverTimer !== null) {
      clearTimeout(hoverTimer);
      hoverTimer = null;
    }
    hoverCard = null;
  }

  function scheduleHoverCard(entry: TimelineEntry, target: EventTarget | null): void {
    if (!(target instanceof HTMLElement)) return;
    if (hoverTimer !== null) clearTimeout(hoverTimer);
    const rect = target.getBoundingClientRect();
    hoverTimer = setTimeout(() => {
      hoverTimer = null;
      hoverCard = {
        fileName: entry.fileName,
        relPath: entry.relPath,
        projectName: entry.projectName,
        status: entry.status,
        modifiedAt: entry.modifiedAt,
        diffAdded: entry.diffAdded,
        diffRemoved: entry.diffRemoved,
        preview: `${entry.changeCount} ${entry.changeCount === 1 ? "change" : "changes"} recorded`,
        anchorRect: rect,
      };
    }, 220);
  }

  onMount(() => {
    return () => clearHoverCard();
  });

  const DAY_HEIGHT = 28;
  const FILE_HEIGHT_WIDE = 40;
  const FILE_HEIGHT_NARROW = 56;
  const VERSION_HEIGHT = 30;
  const OVERSCAN = 6;

  type FlatItem =
    | { kind: "day"; key: string; label: string; hasLineAbove: boolean; height: number }
    | {
        kind: "file";
        key: string;
        entry: TimelineEntry;
        hasBranch: boolean;
        expanded: boolean;
        isFirst: boolean;
        isLast: boolean;
        flashing: boolean;
        height: number;
      }
    | {
        kind: "version";
        key: string;
        entry: TimelineEntry;
        version: TimelineVersion;
        isFirstInBranch: boolean;
        isLastInBranch: boolean;
        height: number;
      };

  let containerEl = $state<HTMLDivElement | null>(null);
  let viewportHeight = $state(480);
  let containerWidth = $state(320);
  let scrollTop = $state(0);
  let expandedIds = $state<Set<number>>(new Set());
  let cursorKey = $state<string | null>(null);
  let flashingIds = $state<Set<number>>(new Set());
  let prevSigById = new Map<number, string>();
  const flashTimers = new Map<number, ReturnType<typeof setTimeout>>();

  let isNarrow = $derived(containerWidth < 360);

  function dayGroupLabel(unixSecs: number): string {
    const d = new Date(unixSecs * 1000);
    const now = new Date();
    const startOfDay = (dt: Date) =>
      new Date(dt.getFullYear(), dt.getMonth(), dt.getDate()).getTime();
    const diffDays = Math.round(
      (startOfDay(now) - startOfDay(d)) / 86_400_000,
    );
    if (diffDays <= 0) return "TODAY";
    if (diffDays === 1) return "YESTERDAY";
    return d
      .toLocaleDateString(undefined, { month: "short", day: "numeric" })
      .toUpperCase();
  }

  function formatRelative(unixSecs: number): string {
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSecs);
    if (diff < 60) return "just now";
    if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} h ago`;
    return `${Math.floor(diff / 86400)} d ago`;
  }

  function formatExact(unixSecs: number): string {
    return new Date(unixSecs * 1000).toLocaleString();
  }

  function formatClock(unixSecs: number): string {
    return new Date(unixSecs * 1000).toLocaleTimeString(undefined, {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
  }

  $effect(() => {
    const nextFlash: number[] = [];
    const seen = new Set<number>();
    for (const entry of entries) {
      seen.add(entry.fileId);
      const sig = `${entry.modifiedAt}:${entry.changeCount}:${entry.diffAdded}:${entry.diffRemoved}`;
      const prev = prevSigById.get(entry.fileId);
      if (prev !== undefined && prev !== sig) {
        nextFlash.push(entry.fileId);
      }
      prevSigById.set(entry.fileId, sig);
    }
    for (const oldId of Array.from(prevSigById.keys())) {
      if (!seen.has(oldId)) prevSigById.delete(oldId);
    }
    if (nextFlash.length > 0) {
      const updated = new Set(flashingIds);
      for (const id of nextFlash) {
        updated.add(id);
        const existingTimer = flashTimers.get(id);
        if (existingTimer) clearTimeout(existingTimer);
        flashTimers.set(
          id,
          setTimeout(() => {
            flashTimers.delete(id);
            const after = new Set(flashingIds);
            after.delete(id);
            flashingIds = after;
          }, 950),
        );
      }
      flashingIds = updated;
    }
  });

  let flatItems = $derived.by(() => {
    const out: FlatItem[] = [];
    const fileH = isNarrow ? FILE_HEIGHT_NARROW : FILE_HEIGHT_WIDE;
    let lastDay = "";
    entries.forEach((entry, idx) => {
      const day = dayGroupLabel(entry.modifiedAt);
      if (day !== lastDay) {
        out.push({
          kind: "day",
          key: `day-${day}`,
          label: day,
          hasLineAbove: idx > 0,
          height: DAY_HEIGHT,
        });
        lastDay = day;
      }
      const hasBranch = entry.versions.length >= 2;
      const expanded = hasBranch && expandedIds.has(entry.fileId);
      out.push({
        kind: "file",
        key: `file-${entry.fileId}`,
        entry,
        hasBranch,
        expanded,
        isFirst: idx === 0,
        isLast: idx === entries.length - 1 && !expanded,
        flashing: flashingIds.has(entry.fileId),
        height: fileH,
      });
      if (expanded) {
        entry.versions.forEach((version, vIdx) => {
          out.push({
            kind: "version",
            key: `ver-${entry.fileId}-${version.id}`,
            entry,
            version,
            isFirstInBranch: vIdx === 0,
            isLastInBranch: vIdx === entry.versions.length - 1,
            height: VERSION_HEIGHT,
          });
        });
      }
    });
    return out;
  });

  let offsets = $derived.by(() => {
    const list: number[] = [];
    let y = 0;
    for (const item of flatItems) {
      list.push(y);
      y += item.height;
    }
    return { list, total: y };
  });

  let visibleRange = $derived.by(() => {
    const n = flatItems.length;
    if (n === 0) return { start: 0, end: 0 };
    let lo = 0;
    let hi = n - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (offsets.list[mid] + flatItems[mid].height < scrollTop) lo = mid + 1;
      else hi = mid;
    }
    const start = Math.max(0, lo - OVERSCAN);
    let end = lo;
    const limit = scrollTop + viewportHeight;
    while (end < n && offsets.list[end] < limit) end++;
    return { start, end: Math.min(n, end + OVERSCAN) };
  });

  let focusableItems = $derived(flatItems.filter((it) => it.kind !== "day"));

  function toggleExpand(fileId: number): void {
    const next = new Set(expandedIds);
    if (next.has(fileId)) next.delete(fileId);
    else next.add(fileId);
    expandedIds = next;
  }

  function scrollKeyIntoView(key: string): void {
    if (!containerEl) return;
    const idx = flatItems.findIndex((it) => it.key === key);
    if (idx === -1) return;
    const top = offsets.list[idx];
    const bottom = top + flatItems[idx].height;
    if (top < containerEl.scrollTop) {
      containerEl.scrollTop = top;
    } else if (bottom > containerEl.scrollTop + containerEl.clientHeight) {
      containerEl.scrollTop = bottom - containerEl.clientHeight;
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (focusableItems.length === 0) return;
    const curIdx = focusableItems.findIndex((it) => it.key === cursorKey);
    const activeIdx = curIdx >= 0 ? curIdx : 0;
    const cur = focusableItems[activeIdx];

    if (event.key === "ArrowDown") {
      event.preventDefault();
      event.stopPropagation();
      const next = focusableItems[Math.min(focusableItems.length - 1, activeIdx + 1)];
      cursorKey = next.key;
      scrollKeyIntoView(next.key);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      const prev = focusableItems[Math.max(0, activeIdx - 1)];
      cursorKey = prev.key;
      scrollKeyIntoView(prev.key);
    } else if (event.key === "ArrowRight" && cur.kind === "file" && cur.hasBranch) {
      event.preventDefault();
      event.stopPropagation();
      if (!expandedIds.has(cur.entry.fileId)) toggleExpand(cur.entry.fileId);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      if (cur.kind === "file" && cur.expanded) {
        toggleExpand(cur.entry.fileId);
      } else if (cur.kind === "version") {
        toggleExpand(cur.entry.fileId);
        cursorKey = `file-${cur.entry.fileId}`;
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      if (cur.kind === "file") {
        onOpenFile(cur.entry.fileId);
      } else if (cur.kind === "version") {
        onOpenVersionCompare(
          cur.entry.fileId,
          cur.version.prevVersionId,
          cur.version.id,
        );
      }
    }
  }

  onMount(() => {
    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver((obs) => {
            const rect = obs[0]?.contentRect;
            if (!rect) return;
            viewportHeight = rect.height;
            containerWidth = rect.width;
          })
        : null;
    if (containerEl) {
      viewportHeight = containerEl.clientHeight || 480;
      containerWidth = containerEl.clientWidth || 320;
      ro?.observe(containerEl);
    }
    return () => {
      ro?.disconnect();
      for (const t of flashTimers.values()) clearTimeout(t);
      flashTimers.clear();
    };
  });
</script>

<div class={["timeline-root", { translucent }]}>
  <div class="timeline-header">
    <span class="timeline-title">Changes</span>
    {#if entries.length > 0}
      <button
        type="button"
        class="timeline-mark-all"
        onclick={onMarkAllReviewed}
      >
        Mark all reviewed
      </button>
    {/if}
  </div>

  {#if entries.length === 0}
    <div class="timeline-empty" role="status">
      Nothing has changed since you last looked.
    </div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="timeline-scroll"
      role="listbox"
      aria-label="Changes timeline"
      tabindex="0"
      bind:this={containerEl}
      onscroll={(e) => {
        clearHoverCard();
        scrollTop = (e.currentTarget as HTMLElement).scrollTop;
      }}
      onkeydown={(e) => {
        if (e.key === "Escape") clearHoverCard();
        handleKeydown(e);
      }}
    >
      <div class="timeline-spacer" style:height={`${offsets.total}px`}>
        {#each flatItems.slice(visibleRange.start, visibleRange.end) as item, relIdx (item.key)}
          {#if item.kind === "day"}
            <div
              class="tl-day"
              style:top={`${offsets.list[visibleRange.start + relIdx]}px`}
              style:height={`${item.height}px`}
            >
              <svg class="tl-svg" width="24" height={item.height} aria-hidden="true">
                {#if item.hasLineAbove}
                  <line x1="12" y1="0" x2="12" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {/if}
              </svg>
              <span class="tl-day-label">{item.label}</span>
            </div>
          {:else if item.kind === "file"}
            <div
              class={["tl-file", { selected: cursorKey === item.key || selectedFileId === item.entry.fileId, flashing: item.flashing, narrow: isNarrow }]}
              style:top={`${offsets.list[visibleRange.start + relIdx]}px`}
              style:height={`${item.height}px`}
              role="option"
              tabindex="-1"
              aria-selected={cursorKey === item.key || selectedFileId === item.entry.fileId}
              data-file-id={item.entry.fileId}
              onpointerenter={(e) => scheduleHoverCard(item.entry, e.currentTarget)}
              onpointerleave={clearHoverCard}
              onpointerdown={clearHoverCard}
            >
              <svg class="tl-svg" width="24" height={item.height} aria-hidden="true">
                {#if !item.isFirst}
                  <line x1="12" y1="0" x2="12" y2={Math.round(item.height / 2)} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                {#if !item.isLast || item.expanded}
                  <line x1="12" y1={Math.round(item.height / 2)} x2="12" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                {#if item.expanded}
                  <line x1="12" y1={Math.round(item.height / 2)} x2="24" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                <circle
                  cx="12"
                  cy={Math.round(item.height / 2)}
                  r="4"
                  fill={item.entry.status === "changed" || item.entry.status === "unread" ? "var(--accent)" : "var(--muted)"}
                />
              </svg>

              <div class="tl-file-content">
                <div class="tl-file-line1">
                  {#if item.hasBranch}
                    <button
                      type="button"
                      class="tl-expand-btn"
                      aria-label={item.expanded ? `Collapse ${formatDisplayFileName(item.entry.fileName, item.entry.relPath, item.entry.projectName)}` : `Expand ${formatDisplayFileName(item.entry.fileName, item.entry.relPath, item.entry.projectName)}`}
                      aria-expanded={item.expanded}
                      onclick={(e) => {
                        e.stopPropagation();
                        toggleExpand(item.entry.fileId);
                      }}
                    >
                      {#if item.expanded}
                        <ChevronDown size={14} strokeWidth={1.75} />
                      {:else}
                        <ChevronRight size={14} strokeWidth={1.75} />
                      {/if}
                    </button>
                  {/if}
                  <button
                    type="button"
                    class={["tl-file-name-btn", { bold: item.entry.status === "changed" || item.entry.status === "unread" }]}
                    onclick={() => {
                      cursorKey = item.key;
                      onOpenFile(item.entry.fileId);
                    }}
                  >
                    {formatDisplayFileName(item.entry.fileName, item.entry.relPath, item.entry.projectName)}
                  </button>
                  {#if !isNarrow}
                    <span class="tl-folder">{item.entry.projectName}</span>
                  {/if}
                  <span class="tl-count">changed {item.entry.changeCount}x</span>
                  {#if !isNarrow && (item.entry.diffAdded > 0 || item.entry.diffRemoved > 0)}
                    <span class="tl-diff">
                      <span class="tl-add">+{item.entry.diffAdded}</span>
                      <span class="tl-del">-{item.entry.diffRemoved}</span>
                    </span>
                  {/if}
                  <span class="tl-time" title={formatExact(item.entry.modifiedAt)}>
                    {formatRelative(item.entry.modifiedAt)}
                  </span>
                </div>
                {#if isNarrow}
                  <div class="tl-file-line2">
                    <span class="tl-folder">{item.entry.projectName}</span>
                    {#if item.entry.diffAdded > 0 || item.entry.diffRemoved > 0}
                      <span class="tl-diff">
                        <span class="tl-add">+{item.entry.diffAdded}</span>
                        <span class="tl-del">-{item.entry.diffRemoved}</span>
                      </span>
                    {/if}
                  </div>
                {/if}
              </div>

              <div class="tl-actions">
                <button
                  type="button"
                  class="tl-icon-btn"
                  aria-label={`Mark ${formatDisplayFileName(item.entry.fileName, item.entry.relPath, item.entry.projectName)} reviewed`}
                  title="Mark reviewed"
                  onclick={(e) => {
                    e.stopPropagation();
                    onMarkReviewed(item.entry.fileId);
                  }}
                >
                  <Check size={14} strokeWidth={2} />
                </button>
                <button
                  type="button"
                  class="tl-icon-btn"
                  aria-label={`Open ${formatDisplayFileName(item.entry.fileName, item.entry.relPath, item.entry.projectName)}`}
                  title="Open"
                  onclick={(e) => {
                    e.stopPropagation();
                    cursorKey = item.key;
                    onOpenFile(item.entry.fileId);
                  }}
                >
                  <ExternalLink size={14} strokeWidth={1.75} />
                </button>
              </div>
            </div>
          {:else}
            <button
              type="button"
              class={["tl-version", { selected: cursorKey === item.key }]}
              style:top={`${offsets.list[visibleRange.start + relIdx]}px`}
              style:height={`${item.height}px`}
              role="option"
              aria-selected={cursorKey === item.key}
              onclick={() => {
                cursorKey = item.key;
                onOpenVersionCompare(item.entry.fileId, item.version.prevVersionId, item.version.id);
              }}
            >
              <svg class="tl-svg" width="44" height={item.height} aria-hidden="true">
                <line x1="12" y1="0" x2="12" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {#if !item.isFirstInBranch}
                  <line x1="28" y1="0" x2="28" y2={Math.round(item.height / 2)} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                {#if item.isFirstInBranch}
                  <line x1="24" y1="0" x2="28" y2={Math.round(item.height / 2)} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                {#if item.isLastInBranch}
                  <line x1="28" y1={Math.round(item.height / 2)} x2="12" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {:else}
                  <line x1="28" y1={Math.round(item.height / 2)} x2="28" y2={item.height} stroke="var(--line)" stroke-width="1.5" />
                {/if}
                <circle cx="28" cy={Math.round(item.height / 2)} r="3" fill="var(--accent)" />
              </svg>
              <span class="tl-ver-num">v{item.version.versionNumber}</span>
              <span class="tl-ver-time" title={formatExact(item.version.createdAt)}>
                {formatClock(item.version.createdAt)}
              </span>
              <span class="tl-ver-source">{item.version.source}</span>
              <span class="tl-diff">
                <span class="tl-add">+{item.version.addedLines}</span>
                <span class="tl-del">-{item.version.removedLines}</span>
              </span>
            </button>
          {/if}
        {/each}
      </div>
    </div>
  {/if}
</div>

<FileHoverCard data={hoverCard} />

<style>
  .timeline-root {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .timeline-header {
    height: 36px;
    padding: 0 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }

  .timeline-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text);
  }

  .timeline-mark-all {
    appearance: none;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .timeline-mark-all:hover {
    background: var(--selected);
  }

  .timeline-empty {
    padding: 24px 16px;
    font-size: 13px;
    color: var(--muted);
    text-align: center;
  }

  .timeline-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    position: relative;
    outline: none;
  }

  .timeline-spacer {
    position: relative;
    width: 100%;
  }

  .tl-day,
  .tl-file,
  .tl-version {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    box-sizing: border-box;
  }

  .tl-day {
    padding-right: 12px;
  }

  .tl-day-label {
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .tl-svg {
    flex-shrink: 0;
    display: block;
  }

  .tl-file {
    padding-right: 8px;
    gap: 6px;
  }

  .tl-file:hover,
  .tl-version:hover {
    background: var(--selected);
  }

  .tl-file.selected,
  .tl-version.selected {
    background: var(--selected);
  }

  .tl-file.flashing {
    animation: timeline-flash 900ms ease-out 1;
  }

  @keyframes timeline-flash {
    0% {
      background: color-mix(in srgb, var(--accent) 26%, transparent);
    }
    100% {
      background: transparent;
    }
  }

  .tl-file-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
  }

  .tl-file-line1,
  .tl-file-line2 {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .tl-expand-btn {
    appearance: none;
    border: 0;
    padding: 0;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .tl-expand-btn:hover {
    color: var(--text);
    background: var(--line);
  }

  .tl-file-name-btn {
    appearance: none;
    border: 0;
    padding: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
  }

  .tl-file-name-btn.bold {
    font-weight: 600;
  }

  .tl-folder {
    font-size: 11px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .tl-count {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .tl-diff {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--mono-font);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .tl-add {
    color: #2f9e44;
  }

  .tl-del {
    color: #e03131;
  }

  .tl-time {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    margin-left: auto;
    flex-shrink: 0;
  }

  .tl-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .tl-icon-btn {
    appearance: none;
    border: 0;
    width: 24px;
    height: 24px;
    padding: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .tl-icon-btn:hover {
    background: var(--line);
    color: var(--text);
  }

  .tl-version {
    appearance: none;
    border: 0;
    padding: 0 12px 0 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    gap: 8px;
    cursor: pointer;
    text-align: left;
    width: 100%;
  }

  .tl-ver-num {
    font-family: var(--mono-font);
    font-size: 11px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .tl-ver-time {
    font-family: var(--mono-font);
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .tl-ver-source {
    font-size: 11px;
    color: var(--muted);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
