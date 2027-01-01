<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Copy from "@lucide/svelte/icons/copy";
  import Minus from "@lucide/svelte/icons/minus";
  import Square from "@lucide/svelte/icons/square";
  import X from "@lucide/svelte/icons/x";

  let isMaximized = $state(false);

  async function syncMaximized(): Promise<void> {
    try {
      isMaximized = await getCurrentWindow().isMaximized();
    } catch {
      // Ignore outside Tauri runtime (e.g. browser proxy).
    }
  }

  onMount(() => {
    void syncMaximized();
    let unlisten: (() => void) | undefined;
    try {
      void getCurrentWindow()
        .onResized(() => {
          void syncMaximized();
        })
        .then((fn) => {
          unlisten = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore outside Tauri runtime.
    }
    return () => {
      unlisten?.();
    };
  });

  async function handleMinimize(): Promise<void> {
    try {
      await getCurrentWindow().minimize();
    } catch (err) {
      console.error("Failed to minimize window:", err);
    }
  }

  async function handleToggleMaximize(): Promise<void> {
    try {
      await getCurrentWindow().toggleMaximize();
      await syncMaximized();
    } catch (err) {
      console.error("Failed to toggle maximize:", err);
    }
  }

  async function handleClose(): Promise<void> {
    try {
      await getCurrentWindow().close();
    } catch (err) {
      console.error("Failed to close window:", err);
    }
  }
</script>

<div
  class="win-controls"
  aria-label="Window controls"
  data-tauri-drag-region="false"
  role="group"
>
  <button
    type="button"
    class="win-ctrl-btn"
    aria-label="Minimize window"
    title="Minimize"
    data-tauri-drag-region="false"
    onmousedown={(e) => e.stopPropagation()}
    ondblclick={(e) => e.stopPropagation()}
    onclick={() => void handleMinimize()}
  >
    <Minus size={14} strokeWidth={1.6} />
  </button>
  <button
    type="button"
    class="win-ctrl-btn"
    aria-label={isMaximized ? "Restore window" : "Maximize window"}
    title={isMaximized ? "Restore" : "Maximize"}
    data-tauri-drag-region="false"
    onmousedown={(e) => e.stopPropagation()}
    ondblclick={(e) => e.stopPropagation()}
    onclick={() => void handleToggleMaximize()}
  >
    {#if isMaximized}
      <Copy size={12} strokeWidth={1.6} />
    {:else}
      <Square size={11} strokeWidth={1.6} />
    {/if}
  </button>
  <button
    type="button"
    class="win-ctrl-btn win-ctrl-close"
    aria-label="Close window"
    title="Close"
    data-tauri-drag-region="false"
    onmousedown={(e) => e.stopPropagation()}
    ondblclick={(e) => e.stopPropagation()}
    onclick={() => void handleClose()}
  >
    <X size={14} strokeWidth={1.6} />
  </button>
</div>

<style>
  .win-controls {
    display: inline-flex;
    align-items: stretch;
    align-self: stretch;
    margin-left: 8px;
    margin-right: -16px;
    flex-shrink: 0;
    position: relative;
    z-index: 2;
  }

  .win-ctrl-btn {
    appearance: none;
    width: 46px;
    height: 100%;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .win-ctrl-btn:hover {
    background: var(--selected);
  }

  .win-ctrl-close:hover {
    background: #c42b1c;
    color: #ffffff;
  }
</style>
