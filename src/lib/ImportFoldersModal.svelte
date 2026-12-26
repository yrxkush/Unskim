<script lang="ts">
  import { onMount } from "svelte";
  import Folder from "@lucide/svelte/icons/folder";
  import X from "@lucide/svelte/icons/x";
  import type { DiscoverProjectsResponse } from "$lib/types";

  interface Props {
    discovery: DiscoverProjectsResponse;
    busy?: boolean;
    onConfirm: (batchId: number, candidateIds: number[]) => void;
    onCancel: () => void;
  }

  let { discovery, busy = false, onConfirm, onCancel }: Props = $props();

  let selectedIds = $state<Set<number>>(new Set());
  let importBtnEl = $state<HTMLButtonElement | null>(null);
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);

  let selectableCandidates = $derived(
    discovery.candidates.filter((c) => c.skipReason === null),
  );
  let candidateRows = $derived(
    discovery.candidates.map((candidate) => ({
      candidate,
      disabled: candidate.skipReason !== null,
      checked: selectedIds.has(candidate.id),
    })),
  );
  let selectedCount = $derived(selectedIds.size);

  onMount(() => {
    const initial = new Set<number>();
    for (const c of discovery.candidates) {
      if (c.preselected && c.skipReason === null) {
        initial.add(c.id);
      }
    }
    selectedIds = initial;
    queueMicrotask(() => {
      if (initial.size > 0) importBtnEl?.focus();
      else cancelBtnEl?.focus();
    });
  });

  function toggleCandidate(id: number): void {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  function selectAll(): void {
    selectedIds = new Set(selectableCandidates.map((c) => c.id));
  }

  function selectNone(): void {
    selectedIds = new Set();
  }

  function handleSubmit(): void {
    if (busy || selectedIds.size === 0) return;
    onConfirm(discovery.batchId, Array.from(selectedIds));
  }

  function handleBackdropClick(event: MouseEvent): void {
    if (event.target === event.currentTarget && !busy) {
      onCancel();
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && !busy) {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="import-backdrop" onclick={handleBackdropClick} onkeydown={handleKeydown}>
  <div
    class="import-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="import-dialog-title"
  >
    <div class="import-header">
      <div class="import-title-wrap">
        <h2 id="import-dialog-title" class="import-title">
          Import projects from {discovery.parentName}
        </h2>
        <p class="import-subtitle">
          Folders containing Markdown are pre-selected. Already added and nested folders are skipped.
        </p>
      </div>
      <button
        type="button"
        class="icon-btn"
        aria-label="Close"
        disabled={busy}
        onclick={onCancel}
      >
        <X size={16} strokeWidth={1.75} />
      </button>
    </div>

    {#if discovery.candidates.length === 0}
      <div class="import-empty">
        No subfolders found in {discovery.parentName}.
      </div>
    {:else}
      <div class="import-toolbar">
        <div class="import-toolbar-actions">
          <button
            type="button"
            class="link-btn"
            disabled={selectableCandidates.length === 0}
            onclick={selectAll}
          >
            Select all
          </button>
          <span class="toolbar-sep" aria-hidden="true">·</span>
          <button
            type="button"
            class="link-btn"
            disabled={selectedCount === 0}
            onclick={selectNone}
          >
            Select none
          </button>
        </div>
        <span class="import-count">{selectedCount} selected</span>
      </div>

      <div class="import-list" role="group" aria-label="Subfolders">
        {#each candidateRows as row (row.candidate.id)}
          <label class={["import-row", { disabled: row.disabled }]}>
            <input
              type="checkbox"
              checked={row.checked}
              disabled={row.disabled}
              onchange={() => toggleCandidate(row.candidate.id)}
            />
            <Folder size={16} strokeWidth={1.75} />
            <span class="import-row-name">{row.candidate.name}</span>
            {#if row.candidate.skipReason}
              <span class="import-badge muted">{row.candidate.skipReason}</span>
            {:else if row.candidate.hasMarkdown}
              <span class="import-badge">Contains Markdown</span>
            {:else}
              <span class="import-badge muted">No Markdown</span>
            {/if}
          </label>
        {/each}
      </div>
    {/if}

    <div class="import-footer">
      <button
        type="button"
        class="btn"
        disabled={busy}
        bind:this={cancelBtnEl}
        onclick={onCancel}
      >
        Cancel
      </button>
      <button
        type="button"
        class="btn btn-primary"
        disabled={busy || selectedCount === 0}
        bind:this={importBtnEl}
        onclick={handleSubmit}
      >
        {selectedCount === 1 ? "Import 1 folder" : `Import ${selectedCount} folders`}
      </button>
    </div>
  </div>
</div>

<style>
  .import-backdrop {
    position: fixed;
    inset: 0;
    z-index: 90;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: color-mix(in srgb, #000000 32%, transparent);
  }

  .import-dialog {
    width: min(520px, 100%);
    max-height: min(600px, calc(100vh - 64px));
    display: flex;
    flex-direction: column;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.22);
    overflow: hidden;
  }

  .import-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 16px 12px;
    border-bottom: 1px solid var(--line);
  }

  .import-title-wrap {
    min-width: 0;
  }

  .import-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .import-subtitle {
    margin: 4px 0 0;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
  }

  .import-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--list);
    font-size: 12px;
  }

  .import-toolbar-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .toolbar-sep {
    color: var(--muted);
  }

  .link-btn {
    appearance: none;
    border: none;
    background: transparent;
    color: var(--accent);
    font-family: var(--ui-font);
    font-size: 12px;
    padding: 2px 4px;
    border-radius: 4px;
    cursor: pointer;
  }

  .link-btn:disabled {
    color: var(--muted);
    cursor: default;
  }

  .import-count {
    color: var(--muted);
  }

  .import-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .import-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--text);
  }

  .import-row:hover:not(.disabled) {
    background: var(--selected);
  }

  .import-row.disabled {
    opacity: 0.62;
    cursor: default;
  }

  .import-row input[type="checkbox"] {
    margin: 0;
    accent-color: var(--accent);
    flex-shrink: 0;
  }

  .import-row-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
  }

  .import-badge {
    flex-shrink: 0;
    font-size: 11px;
    color: var(--text);
    background: var(--selected);
    padding: 2px 6px;
    border-radius: 4px;
  }

  .import-badge.muted {
    color: var(--muted);
    background: transparent;
  }

  .import-empty {
    padding: 32px 16px;
    text-align: center;
    color: var(--muted);
    font-size: 13px;
  }

  .import-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
    background: var(--list);
  }

  .btn {
    appearance: none;
    height: 28px;
    padding: 0 12px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .btn-primary {
    border-color: var(--accent);
    background: var(--accent);
    color: #ffffff;
  }

  .btn-primary:hover:not(:disabled) {
    filter: brightness(0.95);
  }

  .icon-btn {
    appearance: none;
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
    color: var(--text);
  }
</style>
