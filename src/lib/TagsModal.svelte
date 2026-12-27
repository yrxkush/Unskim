<script lang="ts">
  import Tag from "@lucide/svelte/icons/tag";
  import X from "@lucide/svelte/icons/x";

  interface Props {
    fileName: string;
    initialTags: string[];
    allTags: string[];
    onSave: (tags: string[]) => void;
    onClose: () => void;
  }

  let { fileName, initialTags, allTags, onSave, onClose }: Props = $props();

  let draft = $state("");
  let tags = $state<string[]>([]);
  let inputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    tags = [...initialTags];
  });

  $effect(() => {
    inputEl?.focus();
  });

  function normalize(raw: string): string | null {
    const clean = raw
      .trim()
      .toLowerCase()
      .replace(/\s+/g, "-")
      .replace(/[^a-z0-9_-]/g, "")
      .replace(/-+/g, "-")
      .replace(/^[-_]+|[-_]+$/g, "")
      .slice(0, 32);
    return clean.length > 0 ? clean : null;
  }

  let suggestions = $derived.by(() => {
    const q = draft.trim().toLowerCase();
    return allTags
      .filter((t) => !tags.includes(t) && (!q || t.includes(q)))
      .slice(0, 8);
  });

  function addTag(raw: string): void {
    const norm = normalize(raw);
    if (!norm || tags.includes(norm) || tags.length >= 16) return;
    tags = [...tags, norm];
    draft = "";
  }

  function removeTag(name: string): void {
    tags = tags.filter((t) => t !== name);
  }

  function commitAndClose(): void {
    if (draft.trim()) {
      addTag(draft);
    }
    onSave(tags);
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      commitAndClose();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="tags-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
  onkeydown={handleKeydown}
>
  <div
    class="tags-dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="tags-modal-title"
  >
    <div class="tags-header">
      <div class="tags-title-row">
        <Tag size={15} strokeWidth={1.75} />
        <h2 id="tags-modal-title" class="tags-title">Tags · {fileName}</h2>
      </div>
      <button
        type="button"
        class="icon-btn"
        aria-label="Close tags"
        onclick={onClose}
      >
        <X size={16} strokeWidth={1.75} />
      </button>
    </div>

    <div class="tags-body">
      <div class="tags-current" aria-label="Assigned tags">
        {#if tags.length === 0}
          <span class="tags-empty">No tags yet.</span>
        {:else}
          {#each tags as name (name)}
            <span class="tag-chip">
              <span>#{name}</span>
              <button
                type="button"
                class="tag-remove"
                aria-label={`Remove tag ${name}`}
                onclick={() => removeTag(name)}
              >
                <X size={12} strokeWidth={2} />
              </button>
            </span>
          {/each}
        {/if}
      </div>

      <div class="tags-input-row">
        <input
          bind:this={inputEl}
          type="text"
          class="tags-input"
          placeholder="Add tag and press Enter (e.g. auth, backend)…"
          value={draft}
          oninput={(e) => (draft = (e.currentTarget as HTMLInputElement).value)}
          onkeydown={(e) => {
            if (e.key === "Enter" && !e.metaKey && !e.ctrlKey) {
              e.preventDefault();
              if (draft.trim()) addTag(draft);
              else commitAndClose();
            } else if (e.key === "Backspace" && !draft && tags.length > 0) {
              tags = tags.slice(0, -1);
            }
          }}
        />
        <button
          type="button"
          class="btn"
          disabled={!draft.trim() || tags.length >= 16}
          onclick={() => addTag(draft)}
        >
          Add
        </button>
      </div>

      {#if suggestions.length > 0}
        <div class="tags-suggestions">
          <span class="tags-sub-label">Existing</span>
          <div class="tags-sugg-row">
            {#each suggestions as s (s)}
              <button
                type="button"
                class="tag-sugg-btn"
                onclick={() => addTag(s)}
              >
                #{s}
              </button>
            {/each}
          </div>
        </div>
      {/if}
    </div>

    <div class="tags-footer">
      <button type="button" class="btn" onclick={onClose}>Cancel</button>
      <button type="button" class="btn btn-primary" onclick={commitAndClose}>
        Save tags
      </button>
    </div>
  </div>
</div>

<style>
  .tags-backdrop {
    position: fixed;
    inset: 0;
    z-index: 105;
    background: rgba(0, 0, 0, 0.36);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .tags-dialog {
    width: min(440px, calc(100vw - 48px));
    background: var(--reader);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: 0 20px 56px rgba(0, 0, 0, 0.32);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .tags-header {
    padding: 12px 14px 12px 16px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .tags-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .tags-title {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tags-body {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .tags-current {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    min-height: 24px;
    align-items: center;
  }

  .tags-empty {
    font-size: 12px;
    color: var(--muted);
  }

  .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px 2px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    font-size: 12px;
    color: var(--text);
  }

  .tag-remove {
    appearance: none;
    border: 0;
    padding: 0;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .tag-remove:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tags-input-row {
    display: flex;
    gap: 8px;
  }

  .tags-input {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
  }

  .tags-suggestions {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .tags-sub-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .tags-sugg-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tag-sugg-btn {
    appearance: none;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    padding: 2px 8px;
    font-family: var(--ui-font);
    font-size: 12px;
    cursor: pointer;
  }

  .tag-sugg-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tags-footer {
    padding: 10px 16px;
    border-top: 1px solid var(--line);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .icon-btn {
    appearance: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .icon-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .btn {
    appearance: none;
    height: 28px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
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
    opacity: 0.45;
    cursor: default;
  }

  .btn-primary {
    border-color: #0a5fd1;
    background: #0a5fd1;
    color: #ffffff;
  }
</style>
