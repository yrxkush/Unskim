<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import X from "@lucide/svelte/icons/x";
  import type { ImportProgressPayload } from "$lib/types";

  interface Props {
    progress: ImportProgressPayload;
    onCancel: () => void;
    onRetry: () => void;
    onDismiss: () => void;
  }

  let { progress, onCancel, onRetry, onDismiss }: Props = $props();

  let expanded = $state(false);
  let hasDetails = $derived(
    progress.skippedDetails.length > 0 || progress.failedDetails.length > 0,
  );
  let pct = $derived(
    progress.total > 0
      ? Math.min(100, Math.round((progress.index / progress.total) * 100))
      : 0,
  );
  let summaryParts = $derived.by(() => {
    const parts: string[] = [`${progress.added} added`];
    if (progress.skipped > 0) parts.push(`${progress.skipped} skipped`);
    if (progress.failed > 0) parts.push(`${progress.failed} failed`);
    return parts.join(" · ");
  });
</script>

<aside class="import-toast" role="status" aria-live="polite" aria-label="Folder import progress">
  {#if progress.status === "running"}
    <div class="toast-row">
      <div class="toast-copy">
        <div class="toast-title">
          Adding {progress.index} of {progress.total}: {progress.currentName ?? "folder"}
        </div>
        <div class="progress-track" aria-hidden="true">
          <div class="progress-fill" style:width={`${pct}%`}></div>
        </div>
      </div>
      <button type="button" class="toast-btn" onclick={onCancel}>
        Cancel
      </button>
    </div>
  {:else}
    <div class="toast-row">
      <div class="toast-copy">
        <div class="toast-title">
          {progress.status === "cancelled" ? "Import cancelled" : "Import finished"}
        </div>
        <div class="toast-summary">{summaryParts}</div>
      </div>
      <div class="toast-actions">
        {#if progress.canRetry}
          <button type="button" class="toast-btn toast-btn-accent" onclick={onRetry}>
            <RotateCw size={14} strokeWidth={1.75} />
            <span>Retry</span>
          </button>
        {/if}
        <button
          type="button"
          class="toast-icon-btn"
          aria-label="Dismiss"
          onclick={onDismiss}
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </div>
    </div>

    {#if hasDetails}
      <button
        type="button"
        class="details-toggle"
        aria-expanded={expanded}
        onclick={() => (expanded = !expanded)}
      >
        {#if expanded}
          <ChevronUp size={14} strokeWidth={1.75} />
          <span>Hide details</span>
        {:else}
          <ChevronDown size={14} strokeWidth={1.75} />
          <span>Show details</span>
        {/if}
      </button>

      {#if expanded}
        <div class="details-list">
          {#each progress.failedDetails as issue, idx (`fail-${idx}-${issue.name}`)}
            <div class="detail-item">
              <span class="detail-name">{issue.name}</span>
              <span class="detail-reason">Failed: {issue.reason}</span>
            </div>
          {/each}
          {#each progress.skippedDetails as issue, idx (`skip-${idx}-${issue.name}`)}
            <div class="detail-item">
              <span class="detail-name">{issue.name}</span>
              <span class="detail-reason">Skipped: {issue.reason}</span>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
</aside>

<style>
  .import-toast {
    position: fixed;
    right: 16px;
    bottom: 48px;
    z-index: 65;
    width: min(360px, calc(100vw - 32px));
    padding: 12px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--list);
    color: var(--text);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.16);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .toast-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .toast-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .toast-title {
    font-size: 13px;
    font-weight: 600;
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .toast-summary {
    font-size: 12px;
    color: var(--muted);
  }

  .progress-track {
    width: 100%;
    height: 4px;
    border-radius: 2px;
    background: var(--selected);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width var(--motion-duration, 200ms)
      var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
  }

  .toast-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .toast-btn {
    appearance: none;
    height: 26px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    flex-shrink: 0;
  }

  .toast-btn:hover {
    background: var(--selected);
  }

  .toast-btn-accent {
    border-color: var(--accent);
    color: var(--accent);
  }

  .toast-icon-btn {
    appearance: none;
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .toast-icon-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .details-toggle {
    appearance: none;
    align-self: flex-start;
    border: none;
    background: transparent;
    padding: 2px 0;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }

  .details-toggle:hover {
    color: var(--text);
  }

  .details-list {
    max-height: 160px;
    overflow-y: auto;
    border-top: 1px solid var(--line);
    padding-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .detail-item {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
  }

  .detail-name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail-reason {
    color: var(--muted);
    font-size: 11px;
  }

  @media (prefers-reduced-motion: reduce) {
    .progress-fill {
      transition: none;
    }
  }
</style>
