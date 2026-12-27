<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";
  import type { DemoState } from "$lib/types";

  interface Callout {
    num: number;
    label: string;
    x: number;
    y: number;
  }

  interface GuidePage {
    id: number;
    title: string;
    copy: string;
    callouts: Callout[];
    showDemo?: boolean;
    showShortcuts?: boolean;
  }

  interface Props {
    themeMode: "system" | "light" | "dark" | "sepia" | "high-contrast";
    demoState: DemoState;
    demoBusy: boolean;
    onClose: () => void;
    onTryDemo: () => void;
    onRemoveDemo: () => void;
  }

  let {
    themeMode,
    demoState,
    demoBusy,
    onClose,
    onTryDemo,
    onRemoveDemo,
  }: Props = $props();

  let pageIndex = $state(0);

  const PAGES: GuidePage[] = [
    {
      id: 1,
      title: "See what your agents wrote, and what they changed.",
      copy: "Pick your project folders once. Unskim writes inside them only when you press Save or confirm Restore — new and changed Markdown lands in one calm inbox.",
      callouts: [
        { num: 1, label: "Folders and Inbox", x: 14, y: 12 },
        { num: 2, label: "Changed and unread rows", x: 35, y: 20 },
        { num: 3, label: "Focused document reader", x: 75, y: 19 },
      ],
      showDemo: true,
    },
    {
      id: 2,
      title: "Add a folder",
      copy: "Add any local project folder (or opt in to ~/.claude/plans). Existing files are marked read on the first scan; only new or edited Markdown notifies you.",
      callouts: [
        { num: 1, label: "Click Add folder in the sidebar", x: 5, y: 96 },
        { num: 2, label: "Or start from the welcome button", x: 58, y: 39 },
      ],
    },
    {
      id: 3,
      title: "Inbox and unread",
      copy: "Brand-new files appear with a blue dot and bold title. Opening a new file marks it read and saves its first snapshot. Use Mark all read to clear the list.",
      callouts: [
        { num: 1, label: "Inbox view and count", x: 8, y: 12 },
        { num: 2, label: "Unread dot", x: 17, y: 20 },
        { num: 3, label: "Mark all read", x: 36, y: 4 },
      ],
    },
    {
      id: 4,
      title: "Change view",
      copy: "Old on the left, new on the right. Opening a changed file keeps the last-reviewed snapshot until you click Mark reviewed or press r.",
      callouts: [
        { num: 1, label: "Diff chip (+3 -1)", x: 32, y: 21 },
        { num: 2, label: "Last reviewed vs Current", x: 67, y: 26 },
        { num: 3, label: "Mark reviewed (r)", x: 85, y: 11 },
      ],
      showDemo: true,
    },
    {
      id: 5,
      title: "Appearance settings",
      copy: "Open Settings (Cmd+,) to pick System, Light, or Dark theme, switch Solid or Translucent surface, choose which area blurs, and tune blur strength and opacity.",
      callouts: [
        { num: 1, label: "Theme", x: 63, y: 22 },
        { num: 2, label: "Surface & area", x: 63, y: 32 },
        { num: 3, label: "Blur & opacity sliders", x: 61, y: 45 },
      ],
    },
    {
      id: 6,
      title: "Opening files and keyboard shortcuts",
      copy: "Double-click any .md file in Finder, drag it onto the window, or run open -b dev.yrxkush.reader path/to/file.md from your terminal.",
      callouts: [],
      showShortcuts: true,
    },
  ];

  let systemDark = $state(
    typeof window !== "undefined" &&
      window.matchMedia("(prefers-color-scheme: dark)").matches,
  );

  $effect(() => {
    if (typeof window === "undefined") return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    systemDark = mq.matches;
    const onChange = () => {
      systemDark = mq.matches;
    };
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  });

  let imgVariant = $derived<"light" | "dark">(
    themeMode === "dark"
      ? "dark"
      : themeMode === "light"
        ? "light"
        : systemDark
          ? "dark"
          : "light",
  );
  let page = $derived(PAGES[pageIndex]);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      event.stopPropagation();
      if (pageIndex < PAGES.length - 1) pageIndex += 1;
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      if (pageIndex > 0) pageIndex -= 1;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="guide-overlay" role="dialog" aria-modal="true" aria-labelledby="guide-title">
  <header class="guide-header" data-tauri-drag-region>
    <span class="guide-step-label" data-tauri-drag-region>
      Page {pageIndex + 1} of {PAGES.length}
    </span>
    <button
      type="button"
      class="guide-skip-btn"
      onclick={onClose}
    >
      Skip
    </button>
  </header>

  <div class="guide-body">
    <div class="guide-content">
      <h1 id="guide-title" class="guide-title">{page.title}</h1>
      <p class="guide-copy">{page.copy}</p>

      {#if page.showDemo}
        <div class="guide-demo-row">
          <button
            type="button"
            class="guide-btn guide-btn-accent"
            disabled={demoBusy}
            onclick={onTryDemo}
          >
            {!demoState.exists
              ? "Try the demo"
              : !demoState.edited
                ? "Edit demo file"
                : "Demo updated — close to inspect"}
          </button>
          {#if demoState.exists}
            <button
              type="button"
              class="guide-btn"
              disabled={demoBusy}
              onclick={onRemoveDemo}
            >
              Remove demo
            </button>
          {/if}
        </div>
      {/if}

      {#if page.showShortcuts}
        <div class="shortcuts-grid" role="table" aria-label="Keyboard shortcuts">
          <div class="sc-row"><kbd>j</kbd> / <kbd>k</kbd><span>Move down / up in file list</span></div>
          <div class="sc-row"><kbd>Enter</kbd><span>Open selected file</span></div>
          <div class="sc-row"><kbd>d</kbd><span>Toggle change view</span></div>
          <div class="sc-row"><kbd>n</kbd> / <kbd>p</kbd><span>Jump next / previous change</span></div>
          <div class="sc-row"><kbd>r</kbd><span>Mark reviewed (update snapshot)</span></div>
          <div class="sc-row"><kbd>u</kbd><span>Mark unread</span></div>
          <div class="sc-row"><kbd>e</kbd><span>Open in editor</span></div>
          <div class="sc-row"><kbd>⌘,</kbd><span>Open Settings</span></div>
          <div class="sc-row"><kbd>⌘\</kbd><span>Toggle sidebar</span></div>
          <div class="sc-row"><kbd>⌘O</kbd><span>Open standalone file</span></div>
          <div class="sc-row"><kbd>Esc</kbd><span>Return to reading or close</span></div>
        </div>
        <p class="guide-terminal">
          Terminal: <code>open -b dev.yrxkush.reader path/to/file.md</code>
        </p>
      {:else}
        <figure class="guide-figure">
          <div class="guide-shot-wrap">
            <img
              class="guide-shot"
              src={`/guide/page-${page.id}-${imgVariant}.png`}
              alt={page.title}
            />
            {#each page.callouts as pin (pin.num)}
              <span
                class="guide-pin"
                style:left={`${pin.x}%`}
                style:top={`${pin.y}%`}
                aria-hidden="true"
              >
                {pin.num}
              </span>
            {/each}
          </div>
          {#if page.callouts.length > 0}
            <figcaption class="guide-legend">
              {#each page.callouts as pin (pin.num)}
                <span class="guide-legend-item">
                  <span class="guide-legend-num">{pin.num}</span>
                  <span>{pin.label}</span>
                </span>
              {/each}
            </figcaption>
          {/if}
        </figure>
      {/if}
    </div>
  </div>

  <footer class="guide-footer">
    <button
      type="button"
      class="guide-btn"
      disabled={pageIndex === 0}
      onclick={() => (pageIndex -= 1)}
    >
      <ChevronLeft size={16} strokeWidth={1.75} />
      <span>Back</span>
    </button>

    <div class="guide-dots" role="tablist" aria-label="Guide pages">
      {#each PAGES as item, idx (item.id)}
        <button
          type="button"
          role="tab"
          aria-selected={idx === pageIndex}
          aria-label={`Page ${idx + 1}: ${item.title}`}
          class={["guide-dot", { active: idx === pageIndex }]}
          onclick={() => (pageIndex = idx)}
        ></button>
      {/each}
    </div>

    {#if pageIndex < PAGES.length - 1}
      <button
        type="button"
        class="guide-btn guide-btn-accent"
        onclick={() => (pageIndex += 1)}
      >
        <span>Next</span>
        <ChevronRight size={16} strokeWidth={1.75} />
      </button>
    {:else}
      <button type="button" class="guide-btn guide-btn-accent" onclick={onClose}>
        <span>Done</span>
        <X size={16} strokeWidth={1.75} />
      </button>
    {/if}
  </footer>
</div>

<style>
  .guide-overlay {
    position: fixed;
    inset: 0;
    z-index: 60;
    background: var(--reader);
    color: var(--text);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: var(--window-corner-radius, 0px);
    background-clip: padding-box;
  }

  .guide-header {
    height: 52px;
    padding: 0 24px 0 88px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .guide-step-label {
    font-size: 12px;
    color: var(--muted);
    font-family: var(--ui-font);
  }

  .guide-skip-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 4px 8px;
    border-radius: 6px;
    cursor: pointer;
  }

  .guide-skip-btn:hover {
    color: var(--text);
    background: var(--list);
  }

  .guide-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 32px;
    display: flex;
    justify-content: center;
  }

  .guide-content {
    width: 100%;
    max-width: 720px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .guide-title {
    margin: 0;
    font-size: 22px;
    font-weight: 600;
    line-height: 1.3;
  }

  .guide-copy {
    margin: 0;
    font-size: 14px;
    line-height: 1.5;
    color: var(--muted);
    max-width: 68ch;
  }

  .guide-demo-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .guide-figure {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .guide-shot-wrap {
    position: relative;
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
    background: var(--list);
  }

  .guide-shot {
    display: block;
    width: 100%;
    height: auto;
  }

  .guide-pin {
    position: absolute;
    transform: translate(-50%, -50%);
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: var(--accent);
    color: #ffffff;
    font-size: 12px;
    font-weight: 700;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 2px solid var(--reader);
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.25);
    pointer-events: none;
  }

  .guide-legend {
    display: flex;
    flex-wrap: wrap;
    gap: 12px 24px;
    font-size: 12px;
    color: var(--muted);
  }

  .guide-legend-item {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .guide-legend-num {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    background: var(--accent);
    color: #ffffff;
    font-size: 11px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .shortcuts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 8px 24px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--list);
    padding: 16px;
  }

  .sc-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }

  .sc-row kbd {
    font-family: var(--mono-font);
    font-size: 12px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 2px 6px;
    min-width: 24px;
    text-align: center;
  }

  .sc-row span {
    color: var(--muted);
  }

  .guide-terminal {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }

  .guide-terminal code {
    font-family: var(--mono-font);
    font-size: 12px;
    color: var(--text);
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 2px 6px;
  }

  .guide-footer {
    height: 56px;
    padding: 0 24px;
    border-top: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
    background: var(--list);
  }

  .guide-dots {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .guide-dot {
    appearance: none;
    width: 8px;
    height: 8px;
    border: 0;
    border-radius: 2px;
    padding: 0;
    background: var(--line);
    cursor: pointer;
  }

  .guide-dot.active {
    background: var(--accent);
    width: 20px;
  }

  .guide-btn {
    appearance: none;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    padding: 6px 12px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }

  .guide-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .guide-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .guide-btn-accent {
    background: var(--accent);
    border-color: var(--accent);
    color: #ffffff;
  }

  .guide-btn-accent:hover:not(:disabled) {
    opacity: 0.9;
    background: var(--accent);
  }
</style>
