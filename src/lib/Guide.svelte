<script lang="ts">
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";
  import { isWindowsPlatform, resolveUiAppIcon } from "$lib/appIcon";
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
      title: "What this app does",
      copy: "A calm inbox for Markdown files written by your coding agents. Nothing is modified unless you press Save, click a checkbox, or confirm Restore.",
      callouts: [
        { num: 1, label: "Projects and Inbox", x: 105, y: 120 },
        { num: 2, label: "Changes timeline", x: 295, y: 210 },
        { num: 3, label: "Rendered document with math and alerts", x: 760, y: 390 },
      ],
      showDemo: true,
    },
    {
      id: 2,
      title: "Adding and importing folders",
      copy: "Add one or more project folders directly, or scan a parent folder and tick the subfolders that contain Markdown.",
      callouts: [
        { num: 1, label: "Add folders", x: 840, y: 460 },
        { num: 2, label: "Import subfolders in a queue", x: 640, y: 460 },
      ],
    },
    {
      id: 3,
      title: "Changes timeline",
      copy: "Files edited since your last review stay grouped by day. Expand any file with two or more edits to inspect each recorded version.",
      callouts: [
        { num: 1, label: "Expand version branch", x: 245, y: 185 },
        { num: 2, label: "Diff counts and Review button", x: 380, y: 265 },
        { num: 3, label: "Inline word-level diff", x: 760, y: 260 },
      ],
    },
    {
      id: 4,
      title: "Comparing versions",
      copy: "Select any number of recorded versions side by side. Each card always compares against the version just before it in time.",
      callouts: [
        { num: 1, label: "Select all or Clear", x: 145, y: 195 },
        { num: 2, label: "Repeating colour accents", x: 520, y: 115 },
        { num: 3, label: "Scroll sync and change arrows", x: 280, y: 40 },
      ],
    },
    {
      id: 5,
      title: "Split view, centring, task view, navigator",
      copy: "Open up to 8 files side by side. The chosen pane glides to the centre, and Task view (⇧⌘O) lets you overview and reorder everything.",
      callouts: [
        { num: 1, label: "Same width, text size, Close all", x: 500, y: 38 },
        { num: 2, label: "Active pane stays centred", x: 690, y: 300 },
        { num: 3, label: "Bottom navigator jumps and reorders", x: 420, y: 735 },
      ],
    },
    {
      id: 6,
      title: "Sidebar styles and auto-hide",
      copy: "Switch between Classic two-column navigation and the Combined drawer in Settings or by right-clicking either sidebar.",
      callouts: [
        { num: 1, label: "Combined drawer switcher", x: 155, y: 115 },
        { num: 2, label: "Pin open or leave auto-hiding", x: 245, y: 45 },
      ],
    },
    {
      id: 7,
      title: "Editing, checkboxes, Vim",
      copy: "Edit safely with atomic saves, hash checks, and history backups. Clicking a task checkbox updates only that one line, and optional Vim keys live in Settings.",
      callouts: [
        { num: 1, label: "CodeMirror editor with Save", x: 350, y: 215 },
        { num: 2, label: "Live sanitised preview", x: 900, y: 270 },
        { num: 3, label: "Interactive checkboxes", x: 760, y: 345 },
      ],
    },
    {
      id: 8,
      title: "Outline, links, quick open, focus mode",
      copy: "Jump by heading with the Outline (⇧⌘L), follow internal .md links and #anchors safely inside the project, Quick open with ⌘P, or hide chrome with ⇧⌘F.",
      callouts: [
        { num: 1, label: "Right-side Outline panel", x: 1140, y: 215 },
        { num: 2, label: "Internal Markdown links", x: 255, y: 250 },
        { num: 3, label: "Word count and reading time", x: 1140, y: 740 },
      ],
    },
    {
      id: 9,
      title: "Export and print",
      copy: "Open the Share menu on any pane toolbar to export a self-contained HTML file, print or save as PDF (⇧⌘P) with clean light styles, or copy as rich text.",
      callouts: [
        { num: 1, label: "Share menu on pane toolbar", x: 1095, y: 80 },
        { num: 2, label: "Collapsed YAML Properties", x: 250, y: 155 },
        { num: 3, label: "Rendered KaTeX and footnotes", x: 460, y: 510 },
      ],
    },
    {
      id: 10,
      title: "Appearance and shortcuts",
      copy: "Choose System, Light, Dark, Sepia, or High contrast, toggle Vim keys, and drive every action from the keyboard: ⌘P, ⌘K, ⇧⌘O, ⇧⌘L, ⇧⌘F, ⇧⌘P, ⌥⌘W.",
      callouts: [
        { num: 1, label: "Five built-in themes", x: 730, y: 315 },
        { num: 2, label: "Optional Vim keys toggle", x: 730, y: 560 },
      ],
    },
  ];

  let resolvedVariant = $derived.by(() => {
    if (themeMode === "dark" || themeMode === "high-contrast") return "dark";
    if (themeMode === "light" || themeMode === "sepia") return "light";
    if (
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-color-scheme: dark)").matches
    ) {
      return "dark";
    }
    return "light";
  });

  let currentPage = $derived(PAGES[pageIndex]);
  let isFirst = $derived(pageIndex === 0);
  let isLast = $derived(pageIndex === PAGES.length - 1);
  let imageSrc = $derived(
    `/guide/page-${String(currentPage.id).padStart(2, "0")}-${resolvedVariant}.webp`,
  );

  function goPrev(): void {
    if (pageIndex > 0) pageIndex -= 1;
  }

  function goNext(): void {
    if (pageIndex < PAGES.length - 1) pageIndex += 1;
    else onClose();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      goPrev();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      if (pageIndex < PAGES.length - 1) pageIndex += 1;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="guide-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
>
  <div
    class="guide-sheet"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-labelledby="guide-title"
  >
    <header class="guide-header">
      <div class="guide-heading-row">
        <img
          class="guide-logo"
          src={resolveUiAppIcon(isWindowsPlatform(), resolvedVariant === "dark")}
          alt=""
          width="28"
          height="28"
          aria-hidden="true"
        />
        <div class="guide-heading">
          <span class="guide-step">Page {pageIndex + 1} of {PAGES.length}</span>
          <h2 id="guide-title" class="guide-title">{currentPage.title}</h2>
        </div>
      </div>
      <button
        type="button"
        class="icon-btn"
        aria-label="Close guide"
        title="Close guide (Esc)"
        data-tooltip
        onclick={onClose}
      >
        <X size={16} strokeWidth={1.75} />
      </button>
    </header>

    <div class="guide-stage">
      <div class="guide-image-frame">
        {#key imageSrc}
          <img
            src={imageSrc}
            alt={currentPage.title}
            class="guide-img"
            draggable="false"
          />
        {/key}

        <svg
          class="guide-callouts"
          viewBox="0 0 1280 760"
          preserveAspectRatio="xMidYMid meet"
          aria-hidden="true"
        >
          {#each currentPage.callouts as c (c.num)}
            <g class="callout-group">
              <circle cx={c.x} cy={c.y} r="18" class="callout-ring" />
              <circle cx={c.x} cy={c.y} r="15" class="callout-dot" />
              <text x={c.x} y={c.y + 5} text-anchor="middle" class="callout-num">
                {c.num}
              </text>
            </g>
          {/each}
        </svg>
      </div>

      <p class="guide-copy">{currentPage.copy}</p>

      <ol class="guide-legend">
        {#each currentPage.callouts as c (c.num)}
          <li class="guide-legend-item">
            <span class="legend-badge">{c.num}</span>
            <span>{c.label}</span>
          </li>
        {/each}
      </ol>

      {#if currentPage.showDemo}
        <div class="guide-demo-row">
          {#if demoState.exists}
            <button
              type="button"
              class="btn"
              disabled={demoBusy}
              onclick={onRemoveDemo}
            >
              Remove demo project
            </button>
          {:else}
            <button
              type="button"
              class="btn"
              disabled={demoBusy}
              onclick={onTryDemo}
            >
              Try demo project
            </button>
          {/if}
        </div>
      {/if}
    </div>

    <footer class="guide-footer">
      <button type="button" class="btn guide-skip" onclick={onClose}>
        Skip
      </button>

      <div class="guide-dots" role="tablist" aria-label="Guide pages">
        {#each PAGES as p, idx (p.id)}
          <button
            type="button"
            role="tab"
            aria-selected={idx === pageIndex}
            aria-label={`Page ${idx + 1}: ${p.title}`}
            class={["guide-dot", { active: idx === pageIndex }]}
            onclick={() => (pageIndex = idx)}
          ></button>
        {/each}
      </div>

      <div class="guide-nav-btns">
        <button
          type="button"
          class="btn"
          disabled={isFirst}
          onclick={goPrev}
        >
          <ChevronLeft size={16} strokeWidth={1.75} />
          <span>Back</span>
        </button>
        <button type="button" class="btn btn-primary" onclick={goNext}>
          <span>{isLast ? "Done" : "Next"}</span>
          {#if !isLast}
            <ChevronRight size={16} strokeWidth={1.75} />
          {/if}
        </button>
      </div>
    </footer>
  </div>
</div>

<style>
  .guide-backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: rgba(0, 0, 0, 0.48);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .guide-sheet {
    width: min(920px, 100%);
    max-height: min(780px, calc(100vh - 48px));
    background: var(--reader);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.34);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .guide-header {
    padding: 16px 20px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .guide-heading-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .guide-logo {
    width: 28px;
    height: 28px;
    flex-shrink: 0;
    display: block;
  }

  .guide-heading {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .guide-step {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .guide-title {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
  }

  .guide-stage {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .guide-image-frame {
    position: relative;
    width: 100%;
    aspect-ratio: 1280 / 760;
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
    background: var(--list);
  }

  .guide-img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    animation: guideFade 220ms cubic-bezier(0.2, 0, 0, 1);
  }

  @keyframes guideFade {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .guide-callouts {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .callout-ring {
    fill: rgba(0, 0, 0, 0.25);
  }

  .callout-dot {
    fill: var(--accent);
    stroke: #ffffff;
    stroke-width: 2.5;
  }

  .callout-num {
    fill: #ffffff;
    font-family: var(--ui-font);
    font-size: 14px;
    font-weight: 700;
  }

  .guide-copy {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text);
  }

  .guide-legend {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: 12px 20px;
    font-size: 12px;
    color: var(--muted);
  }

  .guide-legend-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .legend-badge {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--accent);
    color: #ffffff;
    font-size: 11px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .guide-demo-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .guide-footer {
    padding: 12px 20px;
    border-top: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .guide-dots {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .guide-dot {
    appearance: none;
    width: 8px;
    height: 8px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--line);
    cursor: pointer;
  }

  .guide-dot.active {
    background: var(--accent);
    width: 16px;
    border-radius: 4px;
  }

  .guide-nav-btns {
    display: flex;
    align-items: center;
    gap: 8px;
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
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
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
    border-color: var(--accent);
    background: var(--accent);
    color: #ffffff;
  }

  .btn-primary:hover:not(:disabled) {
    filter: brightness(0.95);
    background: var(--accent);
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

  @media (prefers-reduced-motion: reduce) {
    .guide-img {
      animation: none;
    }
  }
</style>
