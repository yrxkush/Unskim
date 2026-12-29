<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import MessageSquareReply from "@lucide/svelte/icons/message-square-reply";
  import X from "@lucide/svelte/icons/x";

  interface Props {
    agent: string | null;
    promptSummary: string | null;
    openCommentCount: number;
    submitting?: boolean;
    onApprove: (note: string | null) => void;
    onSendBack: (note: string | null) => void;
    onDismiss: () => void;
  }

  let {
    agent,
    promptSummary,
    openCommentCount,
    submitting = false,
    onApprove,
    onSendBack,
    onDismiss,
  }: Props = $props();

  let note = $state("");
  let trimmedNote = $derived(note.trim() ? note.trim() : null);
</script>

<div class="review-bar" role="region" aria-label="Agent review requested">
  <div class="review-meta">
    <span class="review-pill">Review requested</span>
    {#if agent}
      <span class="review-agent">{agent}</span>
    {/if}
    {#if promptSummary}
      <span class="review-prompt" title={promptSummary}>{promptSummary}</span>
    {/if}
    {#if openCommentCount > 0}
      <span class="review-count">
        {openCommentCount} {openCommentCount === 1 ? "comment" : "comments"}
      </span>
    {/if}
  </div>

  <div class="review-controls">
    <input
      type="text"
      class="review-note-input"
      placeholder="Optional note for agent…"
      aria-label="Optional review note"
      value={note}
      disabled={submitting}
      oninput={(e) => (note = (e.currentTarget as HTMLInputElement).value)}
      onkeydown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "a") {
          e.preventDefault();
          onApprove(trimmedNote);
        } else if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "s") {
          e.preventDefault();
          onSendBack(trimmedNote);
        }
      }}
    />

    <button
      type="button"
      class="review-btn approve"
      disabled={submitting}
      title="Approve (⇧⌘A)"
      data-tooltip
      onclick={() => onApprove(trimmedNote)}
    >
      <Check size={14} strokeWidth={2} />
      <span>Approve</span>
    </button>

    <button
      type="button"
      class="review-btn send-back"
      disabled={submitting || (openCommentCount === 0 && !trimmedNote)}
      title={openCommentCount === 0 && !trimmedNote
        ? "Add a comment or note to send back"
        : "Send back with comments (⇧⌘S)"}
      data-tooltip
      onclick={() => onSendBack(trimmedNote)}
    >
      <MessageSquareReply size={14} strokeWidth={1.85} />
      <span>Send back</span>
    </button>

    <button
      type="button"
      class="review-icon-btn"
      disabled={submitting}
      aria-label="Dismiss review request"
      title="Dismiss review request"
      data-tooltip
      onclick={onDismiss}
    >
      <X size={14} strokeWidth={1.85} />
    </button>
  </div>
</div>

<style>
  .review-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--accent) 8%, var(--list));
    font-family: var(--ui-font);
    flex-shrink: 0;
  }

  .review-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1 1 200px;
  }

  .review-pill {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 2px 6px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .review-agent {
    font-size: 12px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .review-prompt {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .review-count {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .review-controls {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 280px;
    justify-content: flex-end;
    min-width: 0;
  }

  .review-note-input {
    flex: 1 1 140px;
    min-width: 110px;
    max-width: 260px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
  }

  .review-btn {
    appearance: none;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .review-btn.approve {
    border-color: color-mix(in srgb, #2f855a 50%, var(--line));
    color: #2f855a;
  }

  :global(:root[data-theme="dark"]) .review-btn.approve {
    color: #68d391;
  }

  .review-btn.send-back {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--line));
    color: var(--accent);
  }

  .review-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .review-btn:disabled,
  .review-icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .review-icon-btn {
    appearance: none;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .review-icon-btn:hover:not(:disabled) {
    background: var(--selected);
    color: var(--text);
  }
</style>
