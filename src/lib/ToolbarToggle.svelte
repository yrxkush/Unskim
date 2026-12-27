<script lang="ts">
  import Check from "@lucide/svelte/icons/check";

  interface Props {
    label: string;
    pressed: boolean;
    disabled?: boolean;
    ariaLabel?: string;
    onToggle: (next: boolean) => void;
  }

  let {
    label,
    pressed,
    disabled = false,
    ariaLabel,
    onToggle,
  }: Props = $props();
</script>

<button
  type="button"
  class={["toolbar-toggle", { active: pressed }]}
  aria-pressed={pressed}
  aria-label={ariaLabel ?? label}
  {disabled}
  onclick={() => onToggle(!pressed)}
>
  {#if pressed}
    <span class="toggle-check" aria-hidden="true">
      <Check size={14} strokeWidth={2.25} />
    </span>
  {/if}
  <span class="toggle-label">{label}</span>
</button>

<style>
  .toolbar-toggle {
    appearance: none;
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
    flex-shrink: 0;
  }

  .toolbar-toggle:hover:not(:disabled):not(.active) {
    background: var(--selected);
  }

  .toolbar-toggle:active:not(:disabled) {
    opacity: 0.72;
  }

  .toolbar-toggle.active {
    background: var(--accent);
    border-color: var(--accent);
    color: #ffffff;
  }

  .toolbar-toggle.active:hover:not(:disabled) {
    filter: brightness(0.95);
  }

  .toolbar-toggle:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .toggle-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
  }

  .toggle-label {
    line-height: 1;
  }
</style>
