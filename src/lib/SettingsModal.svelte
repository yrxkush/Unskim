<script lang="ts">
  import Bell from "@lucide/svelte/icons/bell";
  import BellOff from "@lucide/svelte/icons/bell-off";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CheckSquare from "@lucide/svelte/icons/check-square";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Columns2 from "@lucide/svelte/icons/columns-2";
  import Compass from "@lucide/svelte/icons/compass";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import Gauge from "@lucide/svelte/icons/gauge";
  import History from "@lucide/svelte/icons/history";
  import Info from "@lucide/svelte/icons/info";
  import Keyboard from "@lucide/svelte/icons/keyboard";
  import Layers from "@lucide/svelte/icons/layers";
  import LayoutList from "@lucide/svelte/icons/layout-list";
  import ListTree from "@lucide/svelte/icons/list-tree";
  import Minus from "@lucide/svelte/icons/minus";
  import Palette from "@lucide/svelte/icons/palette";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Pin from "@lucide/svelte/icons/pin";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Settings from "@lucide/svelte/icons/settings";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import SquarePen from "@lucide/svelte/icons/square-pen";
  import Terminal from "@lucide/svelte/icons/terminal";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Type from "@lucide/svelte/icons/type";
  import Wrench from "@lucide/svelte/icons/wrench";
  import X from "@lucide/svelte/icons/x";
  import { isWindowsPlatform, resolveUiAppIcon } from "$lib/appIcon";
  import {
    ALT_KEY,
    CLI_INSTALL_LABEL,
    IS_WINDOWS,
    REDUCE_MOTION_NAME,
    TRANSPARENCY_SETTING_NAME,
    formatShortcut,
  } from "$lib/platform";
  import { THEMES, type ThemePref } from "$lib/themes";
  import type {
    CliStatusInfo,
    DocFont,
    HistoryStatus,
    LineWidth,
    ProjectSummary,
    RowDensity,
    SidebarStyle,
    SortMode,
  } from "$lib/types";

  type CategoryId =
    | "general"
    | "appearance"
    | "reading"
    | "editor"
    | "folders"
    | "history"
    | "cli"
    | "shortcuts"
    | "advanced"
    | "about";

  type SurfaceMode = "solid" | "translucent";
  type TranslucentArea = "full" | "sidebars" | "document";

  interface Props {
    sidebarStyle: SidebarStyle;
    autoHideSidebar: boolean;
    drawerPinned: boolean;
    showPaneNavigator: boolean;
    defaultView: "inbox" | "all";
    restoreOpenPanes?: boolean;
    showStatsFooter: boolean;
    confirmCloseMultiple: boolean;
    rowDensity: RowDensity;
    theme: ThemePref;
    isDark: boolean;
    refreshRateCap?: 60 | 120;
    reduceMotionOverride?: "system" | "reduce";
    surface: SurfaceMode;
    effectiveSurface: SurfaceMode;
    reduceTransparency: boolean;
    translucentArea: TranslucentArea;
    surfaceControlsDisabled: boolean;
    blurAvailable: boolean;
    blurRadius: number;
    minBlurRadius: number;
    maxBlurRadius: number;
    bgOpacity: number;
    minBgOpacity: number;
    maxBgOpacity: number;
    sortBy: SortMode;
    docFont: DocFont;
    displayedFontSize: number;
    minFontSize: number;
    maxFontSize: number;
    sameTextSize: boolean;
    lineWidth: LineWidth;
    docLineHeight?: number;
    paragraphSpacing?: number;
    codeWordWrap?: boolean;
    preferredDiffMode?: "auto" | "lines" | "split" | "sections";
    autoOpenOutline: boolean;
    defaultDiffView: boolean;
    expandFrontMatter: boolean;
    showProvenanceBar?: boolean;
    autoRealityCheck?: boolean;
    realityCheckSymbols?: boolean;
    groupStacks?: boolean;
    editorCommand: string;
    editors: ReadonlyArray<{ id: string; label: string }>;
    vimMode: boolean;
    editorTabSize?: 2 | 4;
    editorWordWrap?: boolean;
    editorDefaultPreview: boolean;
    interactiveCheckboxes: boolean;
    projects: ProjectSummary[];
    hasClaudePlans: boolean;
    claudePlansAdded: boolean;
    importDiscovering: boolean;
    historyStatus: HistoryStatus;
    historyBusy: boolean;
    perfOverlayOpen: boolean;
    cliStatus?: CliStatusInfo | null;
    cliBusy?: boolean;
    cliNotice?: string | null;
    onInstallCli?: () => void;
    onRefreshCliStatus?: () => void;
    onClose: () => void;
    onSetSidebarStyle: (v: SidebarStyle) => void;
    onSetAutoHideSidebar: (v: boolean) => void;
    onSetDrawerPinned: (v: boolean) => void;
    onSetShowPaneNavigator: (v: boolean) => void;
    onSetDefaultView: (v: "inbox" | "all") => void;
    onSetRestoreOpenPanes?: (v: boolean) => void;
    onSetShowStatsFooter: (v: boolean) => void;
    onSetConfirmCloseMultiple: (v: boolean) => void;
    onSetRowDensity: (v: RowDensity) => void;
    onSetTheme: (v: ThemePref) => void;
    onSetRefreshRateCap?: (v: 60 | 120) => void;
    onSetReduceMotionOverride?: (v: "system" | "reduce") => void;
    onSetSurface: (v: SurfaceMode) => void;
    onSetTranslucentArea: (v: TranslucentArea) => void;
    onSetBlurRadius: (v: number) => void;
    onSetBgOpacity: (v: number) => void;
    onResetAppearance: () => void;
    onSetSortBy: (v: SortMode) => void;
    onSetDocFont: (v: DocFont) => void;
    onSetFontSize: (v: number) => void;
    onSetSameTextSize: (v: boolean) => void;
    onSetLineWidth: (v: LineWidth) => void;
    onSetDocLineHeight?: (v: number) => void;
    onSetParagraphSpacing?: (v: number) => void;
    onSetCodeWordWrap?: (v: boolean) => void;
    onSetPreferredDiffMode?: (v: "auto" | "lines" | "split" | "sections") => void;
    onSetAutoOpenOutline: (v: boolean) => void;
    onSetDefaultDiffView: (v: boolean) => void;
    onSetExpandFrontMatter: (v: boolean) => void;
    onSetShowProvenanceBar?: (v: boolean) => void;
    onSetAutoRealityCheck?: (v: boolean) => void;
    onSetRealityCheckSymbols?: (v: boolean) => void;
    onSetGroupStacks?: (v: boolean) => void;
    onSetEditor: (v: string) => void;
    onSetVimMode: (v: boolean) => void;
    onSetEditorTabSize?: (v: 2 | 4) => void;
    onSetEditorWordWrap?: (v: boolean) => void;
    onSetEditorDefaultPreview: (v: boolean) => void;
    onSetInteractiveCheckboxes: (v: boolean) => void;
    onAddClaudePlans: () => void;
    onImportProjects: () => void;
    onAddFolder: () => void;
    onToggleMute: (p: ProjectSummary) => void;
    onRemoveProject: (p: ProjectSummary) => void;
    onToggleHistoryEnabled: (v: boolean) => void;
    onDeleteAllHistory: () => void;
    onTogglePerfOverlay: (v: boolean) => void;
    onOpenGuide: () => void;
    onResetLayout: () => void;
    onResetAllUiPrefs: () => void;
  }

  let props: Props = $props();

  const CATEGORIES: Array<{
    id: CategoryId;
    label: string;
    group: 0 | 1 | 2;
  }> = [
    { id: "general", label: "General", group: 0 },
    { id: "appearance", label: "Appearance", group: 0 },
    { id: "reading", label: "Reading", group: 0 },
    { id: "editor", label: "Editor", group: 0 },
    { id: "folders", label: "Folders", group: 1 },
    { id: "history", label: "History", group: 1 },
    { id: "cli", label: "Agent & CLI", group: 2 },
    { id: "shortcuts", label: "Shortcuts", group: 2 },
    { id: "advanced", label: "Advanced", group: 2 },
    { id: "about", label: "About", group: 2 },
  ];

  const APP_VERSION =
    typeof __APP_VERSION__ === "string" ? __APP_VERSION__ : "0.5.0";

  const CLAUDE_HOOK_SNIPPET = `{
  "hooks": {
    "PostToolUse": [{
      "matcher": "Edit|Write",
      "hooks": [{ "type": "command", "command": "unskim hook claude-post-tool --best-effort" }]
    }],
    "Stop": [{
      "hooks": [{ "type": "command", "command": "unskim hook claude-stop --wait --format markdown", "timeout": 1800 }]
    }]
  }
}`;
  const CODEX_HOOK_SNIPPET = `notify = ["unskim", "hook", "codex-notify", "--best-effort"]`;
  const CURSOR_HOOK_SNIPPET = `unskim hook cursor --best-effort`;

  function copySnippet(text: string): void {
    void navigator.clipboard?.writeText(text).catch(() => {});
  }

  const SHORTCUTS: Array<{ keys: string; desc: string }> = [
    { keys: `${formatShortcut("T")}  /  ${formatShortcut("\\")}`, desc: "Show or hide sidebar / drawer" },
    { keys: formatShortcut("P"), desc: "Quick open file (fuzzy search)" },
    { keys: formatShortcut("K"), desc: "Search contents and commands" },
    { keys: formatShortcut("O", { shift: true }), desc: "Task view (3+ panes)" },
    { keys: formatShortcut("L", { shift: true }), desc: "Toggle document outline" },
    { keys: formatShortcut("F", { shift: true }), desc: "Toggle focus mode" },
    { keys: formatShortcut("P", { shift: true }), desc: "Print or save as PDF" },
    { keys: formatShortcut("E"), desc: "Toggle source editor" },
    { keys: formatShortcut("W"), desc: "Close focused pane" },
    { keys: formatShortcut("W", { alt: true }), desc: "Close all panes" },
    { keys: `${formatShortcut("1")} – ${formatShortcut("9")}`, desc: "Jump to open pane (up to 15 in Task view)" },
    { keys: `${formatShortcut("=")} / ${formatShortcut("-")} / ${formatShortcut("0")}`, desc: "Text size up, down, reset" },
    { keys: formatShortcut("R"), desc: "Reload focused document" },
    { keys: formatShortcut(","), desc: "Open or close Settings" },
    { keys: formatShortcut("D", { shift: true }), desc: "Toggle performance overlay" },
    { keys: formatShortcut("C", { shift: true }), desc: "Toggle Reality Check panel" },
    { keys: `${ALT_KEY} Double-click`, desc: "Edit at clicked source line" },
    { keys: `${IS_WINDOWS ? "Shift+R" : "⇧R"}`, desc: "Revert focused diff hunk" },
    { keys: `${formatShortcut("A", { shift: true })} / ${formatShortcut("S", { shift: true })}`, desc: "Approve or send back CLI review" },
    { keys: `p / a / t / ${IS_WINDOWS ? "Shift+D" : "⇧D"}`, desc: "Pin, archive, tags, toggle decision" },
    { keys: "j / k  ·  Enter", desc: "Move selection and open" },
    { keys: "Esc", desc: "Leave focus mode, Task view, or modal" },
  ];

  let activeCategory = $state<CategoryId>("general");
  let navHistory = $state<CategoryId[]>(["general"]);
  let navIdx = $state(0);

  let canGoBack = $derived(navIdx > 0);
  let canGoForward = $derived(navIdx < navHistory.length - 1);
  let activeLabel = $derived(
    CATEGORIES.find((c) => c.id === activeCategory)?.label ?? "Settings",
  );

  function selectCategory(id: CategoryId): void {
    if (id === activeCategory) return;
    activeCategory = id;
    const next = navHistory.slice(0, navIdx + 1);
    next.push(id);
    navHistory = next;
    navIdx = next.length - 1;
  }

  function goBack(): void {
    if (!canGoBack) return;
    navIdx -= 1;
    activeCategory = navHistory[navIdx];
  }

  function goForward(): void {
    if (!canGoForward) return;
    navIdx += 1;
    activeCategory = navHistory[navIdx];
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
</script>

<div
  class="settings-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) props.onClose();
  }}
>
  <div
    class="settings-window"
    role="dialog"
    aria-modal="true"
    aria-labelledby="settings-heading-title"
  >
    <aside class="settings-rail" aria-label="Settings categories">
      <div class="rail-header">
        <img
          class="rail-logo"
          src={resolveUiAppIcon(isWindowsPlatform(), props.isDark)}
          alt=""
          width="20"
          height="20"
          aria-hidden="true"
        />
        <span class="rail-app-label">Settings</span>
      </div>

      <nav class="rail-nav">
        {#each CATEGORIES as cat, idx (cat.id)}
          {#if idx > 0 && CATEGORIES[idx - 1].group !== cat.group}
            <div class="rail-sep" aria-hidden="true"></div>
          {/if}
          <button
            type="button"
            class={["rail-item", { active: activeCategory === cat.id }]}
            aria-current={activeCategory === cat.id ? "page" : undefined}
            onclick={() => selectCategory(cat.id)}
          >
            <span class="rail-icon" aria-hidden="true">
              {#if cat.id === "general"}
                <Settings size={15} strokeWidth={1.75} />
              {:else if cat.id === "appearance"}
                <Palette size={15} strokeWidth={1.75} />
              {:else if cat.id === "reading"}
                <BookOpen size={15} strokeWidth={1.75} />
              {:else if cat.id === "editor"}
                <SquarePen size={15} strokeWidth={1.75} />
              {:else if cat.id === "folders"}
                <Folder size={15} strokeWidth={1.75} />
              {:else if cat.id === "history"}
                <History size={15} strokeWidth={1.75} />
              {:else if cat.id === "cli"}
                <Terminal size={15} strokeWidth={1.75} />
              {:else if cat.id === "shortcuts"}
                <Keyboard size={15} strokeWidth={1.75} />
              {:else if cat.id === "about"}
                <Info size={15} strokeWidth={1.75} />
              {:else}
                <Wrench size={15} strokeWidth={1.75} />
              {/if}
            </span>
            <span>{cat.label}</span>
          </button>
        {/each}
      </nav>
    </aside>

    <section class="settings-content">
      <header class="content-header">
        <div class="content-header-left">
          <div class="history-pills" role="group" aria-label="Settings navigation">
            <button
              type="button"
              class="nav-arrow-btn"
              disabled={!canGoBack}
              aria-label="Back"
              onclick={goBack}
            >
              <ChevronLeft size={15} strokeWidth={1.75} />
            </button>
            <button
              type="button"
              class="nav-arrow-btn"
              disabled={!canGoForward}
              aria-label="Forward"
              onclick={goForward}
            >
              <ChevronRight size={15} strokeWidth={1.75} />
            </button>
          </div>
          <h2 id="settings-heading-title" class="content-title">{activeLabel}</h2>
        </div>

        <button
          type="button"
          class="close-btn"
          aria-label="Close settings"
          title="Close settings (Esc)"
          onclick={props.onClose}
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </header>

      <div class="content-scroll">
        {#if activeCategory === "general"}
          <div class="group-block">
            <div class="group-label">Sidebar &amp; Layout</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><PanelLeft size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Sidebar style</span>
                    <span class="row-desc">Two columns or one combined drawer.</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Sidebar style">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.sidebarStyle === "classic" }]}
                    onclick={() => props.onSetSidebarStyle("classic")}
                  >
                    Classic
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.sidebarStyle === "combined" }]}
                    onclick={() => props.onSetSidebarStyle("combined")}
                  >
                    Combined
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><SlidersHorizontal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Auto-hide sidebar</span>
                    <span class="row-desc">Slide out on left edge hover or {formatShortcut("T")} / {formatShortcut("\\")}.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.autoHideSidebar}
                  aria-label="Auto-hide sidebar"
                  class={["switch", { on: props.autoHideSidebar }]}
                  onclick={() => props.onSetAutoHideSidebar(!props.autoHideSidebar)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class={["card-row", { muted: !props.autoHideSidebar }]}>
                <div class="row-left">
                  <span class="tile tile-purple"><Pin size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Pin sidebar open</span>
                    <span class="row-desc">
                      {props.autoHideSidebar
                        ? "Keep the auto-hide drawer docked beside panes instead of overlaying."
                        : "Enable Auto-hide sidebar to pin or float the drawer."}
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.autoHideSidebar && props.drawerPinned}
                  aria-label="Pin sidebar open"
                  disabled={!props.autoHideSidebar}
                  class={["switch", { on: props.autoHideSidebar && props.drawerPinned }]}
                  onclick={() => props.onSetDrawerPinned(!props.drawerPinned)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><Columns2 size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Pane navigator bar</span>
                    <span class="row-desc">Show quick chips at the bottom with 2+ panes.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.showPaneNavigator}
                  aria-label="Show pane navigator"
                  class={["switch", { on: props.showPaneNavigator }]}
                  onclick={() => props.onSetShowPaneNavigator(!props.showPaneNavigator)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Behaviour</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><Compass size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Default view on launch</span>
                    <span class="row-desc">Start in Changes timeline or All files.</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Default view">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.defaultView === "inbox" }]}
                    onclick={() => props.onSetDefaultView("inbox")}
                  >
                    Inbox
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.defaultView === "all" }]}
                    onclick={() => props.onSetDefaultView("all")}
                  >
                    All files
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-green"><FileText size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Show word count &amp; reading time</span>
                    <span class="row-desc">Display stats footer at the bottom of each pane.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.showStatsFooter}
                  aria-label="Show word count and reading time"
                  class={["switch", { on: props.showStatsFooter }]}
                  onclick={() => props.onSetShowStatsFooter(!props.showStatsFooter)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><History size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Restore open panes on launch</span>
                    <span class="row-desc">Reopen your last split-view files (up to 15) when starting.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.restoreOpenPanes ?? true}
                  aria-label="Restore open panes on launch"
                  class={["switch", { on: props.restoreOpenPanes ?? true }]}
                  onclick={() => props.onSetRestoreOpenPanes?.(!(props.restoreOpenPanes ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-red"><TriangleAlert size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Confirm before Close all</span>
                    <span class="row-desc">Prompt when closing 2+ open panes (unsaved edits always ask).</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.confirmCloseMultiple}
                  aria-label="Confirm before Close all"
                  class={["switch", { on: props.confirmCloseMultiple }]}
                  onclick={() => props.onSetConfirmCloseMultiple(!props.confirmCloseMultiple)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            </div>
          </div>

        {:else if activeCategory === "appearance"}
          <div class="group-block">
            <div class="group-label-row">
              <span class="group-label">Theme &amp; Surface</span>
              <button type="button" class="btn-small" onclick={props.onResetAppearance}>
                Reset appearance
              </button>
            </div>
            <div class="settings-card">
              <div class="card-row theme-picker-row">
                <div class="row-left">
                  <span class="tile tile-blue"><Palette size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Theme</span>
                    <span class="row-desc">{THEMES.length} themes — light, tinted, and dark.</span>
                  </div>
                </div>
                <div class="theme-grid" role="group" aria-label="Theme">
                  {#each THEMES as t (t.id)}
                    <button
                      type="button"
                      class={["theme-swatch-btn", { active: props.theme === t.id }]}
                      aria-pressed={props.theme === t.id}
                      onclick={() => props.onSetTheme(t.id)}
                    >
                      <span
                        class="theme-swatch-preview"
                        style:background={t.swatch.reader}
                        aria-hidden="true"
                      >
                        <span
                          class="swatch-rail"
                          style:background={t.swatch.sidebar}
                        ></span>
                        <span
                          class="swatch-dot"
                          style:background={t.swatch.accent}
                        ></span>
                        <span
                          class="swatch-bar"
                          style:background={t.swatch.text}
                        ></span>
                      </span>
                      <span class="theme-swatch-label">{t.label}</span>
                    </button>
                  {/each}
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><Layers size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Surface</span>
                    {#if props.reduceTransparency}
                      <span class="row-desc">Locked to Solid by {TRANSPARENCY_SETTING_NAME}.</span>
                    {/if}
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Surface">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.effectiveSurface === "solid" }]}
                    disabled={props.reduceTransparency}
                    onclick={() => props.onSetSurface("solid")}
                  >
                    Solid
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.effectiveSurface === "translucent" }]}
                    disabled={props.reduceTransparency}
                    onclick={() => props.onSetSurface("translucent")}
                  >
                    Translucent
                  </button>
                </div>
              </div>

              <div class={["card-row", { muted: props.surfaceControlsDisabled }]}>
                <div class="row-left">
                  <span class="tile tile-teal"><Sparkles size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Translucent area</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Translucent area">
                  {#each [
                    ["full", "Full app"],
                    ["sidebars", "Sidebars only"],
                    ["document", "Document only"],
                  ] as [id, label] (id)}
                    <button
                      type="button"
                      class={["seg-opt", { active: props.translucentArea === id }]}
                      disabled={props.surfaceControlsDisabled}
                      onclick={() => props.onSetTranslucentArea(id as TranslucentArea)}
                    >
                      {label}
                    </button>
                  {/each}
                </div>
              </div>

              {#if props.blurAvailable}
                <div class={["card-row", { muted: props.surfaceControlsDisabled }]}>
                  <div class="row-left">
                    <span class="tile tile-purple"><SlidersHorizontal size={14} strokeWidth={1.9} /></span>
                    <label for="s-blur" class="row-title">Blur radius</label>
                  </div>
                  <div class="slider-control">
                    <input
                      id="s-blur"
                      type="range"
                      min={props.minBlurRadius}
                      max={props.maxBlurRadius}
                      step="1"
                      value={props.blurRadius}
                      disabled={props.surfaceControlsDisabled}
                      oninput={(e) => props.onSetBlurRadius(Number((e.currentTarget as HTMLInputElement).value))}
                    />
                    <span class="slider-value">{props.blurRadius}</span>
                  </div>
                </div>
              {/if}

              <div class={["card-row", { muted: props.surfaceControlsDisabled }]}>
                <div class="row-left">
                  <span class="tile tile-gray"><Layers size={14} strokeWidth={1.9} /></span>
                  <label for="s-opacity" class="row-title">Background opacity</label>
                </div>
                <div class="slider-control">
                  <input
                    id="s-opacity"
                    type="range"
                    min={props.minBgOpacity}
                    max={props.maxBgOpacity}
                    step="1"
                    value={props.bgOpacity}
                    disabled={props.surfaceControlsDisabled}
                    oninput={(e) => props.onSetBgOpacity(Number((e.currentTarget as HTMLInputElement).value))}
                  />
                  <span class="slider-value">{props.bgOpacity}%</span>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-green"><LayoutList size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">File list density</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="File list density">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.rowDensity === "comfortable" }]}
                    onclick={() => props.onSetRowDensity("comfortable")}
                  >
                    Comfortable
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.rowDensity === "compact" }]}
                    onclick={() => props.onSetRowDensity("compact")}
                  >
                    Compact
                  </button>
                </div>
              </div>
            </div>
          </div>

        {:else if activeCategory === "reading"}
          <div class="group-block">
            <div class="group-label">Typography</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><Type size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Document font</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Document font">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.docFont === "serif" }]}
                    onclick={() => props.onSetDocFont("serif")}
                  >
                    Serif
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.docFont === "sans" }]}
                    onclick={() => props.onSetDocFont("sans")}
                  >
                    Sans
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><BookOpen size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Text size</span>
                  </div>
                </div>
                <div class="stepper">
                  <button
                    type="button"
                    class="step-btn"
                    disabled={props.displayedFontSize <= props.minFontSize}
                    aria-label="Decrease text size"
                    onclick={() => props.onSetFontSize(props.displayedFontSize - 1)}
                  >
                    <Minus size={14} strokeWidth={1.75} />
                  </button>
                  <span class="stepper-value">{props.displayedFontSize}px</span>
                  <button
                    type="button"
                    class="step-btn"
                    disabled={props.displayedFontSize >= props.maxFontSize}
                    aria-label="Increase text size"
                    onclick={() => props.onSetFontSize(props.displayedFontSize + 1)}
                  >
                    <Plus size={14} strokeWidth={1.75} />
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><Columns2 size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Same text size in all panes</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.sameTextSize}
                  aria-label="Same text size in all panes"
                  class={["switch", { on: props.sameTextSize }]}
                  onclick={() => props.onSetSameTextSize(!props.sameTextSize)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><SlidersHorizontal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Line width</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Line width">
                  {#each [60, 72, 84] as w (w)}
                    <button
                      type="button"
                      class={["seg-opt", { active: props.lineWidth === w }]}
                      onclick={() => props.onSetLineWidth(w as LineWidth)}
                    >
                      {w}ch
                    </button>
                  {/each}
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><Type size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Line spacing</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Line spacing">
                  {#each [
                    [1.45, "Compact"],
                    [1.6, "Default"],
                    [1.8, "Relaxed"],
                  ] as [val, label] (val)}
                    <button
                      type="button"
                      class={["seg-opt", { active: Math.abs((props.docLineHeight ?? 1.6) - (val as number)) < 0.02 }]}
                      onclick={() => props.onSetDocLineHeight?.(val as number)}
                    >
                      {label}
                    </button>
                  {/each}
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-gray"><LayoutList size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Paragraph spacing</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Paragraph spacing">
                  {#each [
                    [10, "Tight"],
                    [16, "Default"],
                    [24, "Airy"],
                  ] as [val, label] (val)}
                    <button
                      type="button"
                      class={["seg-opt", { active: (props.paragraphSpacing ?? 16) === val }]}
                      onclick={() => props.onSetParagraphSpacing?.(val as number)}
                    >
                      {label}
                    </button>
                  {/each}
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><FileText size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Wrap long code lines</span>
                    <span class="row-desc">Off scrolls fenced code blocks horizontally.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.codeWordWrap ?? true}
                  aria-label="Wrap long code lines"
                  class={["switch", { on: props.codeWordWrap ?? true }]}
                  onclick={() => props.onSetCodeWordWrap?.(!(props.codeWordWrap ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Documents</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><LayoutList size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Sort files by</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Sort files by">
                  <button
                    type="button"
                    class={["seg-opt", { active: props.sortBy === "date" }]}
                    onclick={() => props.onSetSortBy("date")}
                  >
                    Date
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: props.sortBy === "name" }]}
                    onclick={() => props.onSetSortBy("name")}
                  >
                    Name
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><FileDiff size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Default diff layout</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Default diff layout">
                  {#each [
                    ["auto", "Auto"],
                    ["lines", "Lines"],
                    ["split", "Split"],
                    ["sections", "Sections"],
                  ] as [id, label] (id)}
                    <button
                      type="button"
                      class={["seg-opt", { active: (props.preferredDiffMode ?? "auto") === id }]}
                      onclick={() => props.onSetPreferredDiffMode?.(id as "auto" | "lines" | "split" | "sections")}
                    >
                      {label}
                    </button>
                  {/each}
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-green"><ListTree size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Auto-open Outline on load</span>
                    <span class="row-desc">Show heading panel when a file has headings.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.autoOpenOutline}
                  aria-label="Auto-open Outline on load"
                  class={["switch", { on: props.autoOpenOutline }]}
                  onclick={() => props.onSetAutoOpenOutline(!props.autoOpenOutline)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-red"><FileDiff size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Open changed files in diff view</span>
                    <span class="row-desc">Off opens changed files directly in Read view.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.defaultDiffView}
                  aria-label="Open changed files in diff view"
                  class={["switch", { on: props.defaultDiffView }]}
                  onclick={() => props.onSetDefaultDiffView(!props.defaultDiffView)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-gray"><FileText size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Expand YAML Properties by default</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.expandFrontMatter}
                  aria-label="Expand YAML Properties by default"
                  class={["switch", { on: props.expandFrontMatter }]}
                  onclick={() => props.onSetExpandFrontMatter(!props.expandFrontMatter)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><Compass size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Show provenance bar</span>
                    <span class="row-desc">Display agent, branch, session, and prompt summary.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.showProvenanceBar ?? true}
                  aria-label="Show provenance bar"
                  class={["switch", { on: props.showProvenanceBar ?? true }]}
                  onclick={() => props.onSetShowProvenanceBar?.(!(props.showProvenanceBar ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><TriangleAlert size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Auto-run Reality Check</span>
                    <span class="row-desc">Verify file paths, line numbers, and scripts offline.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.autoRealityCheck ?? true}
                  aria-label="Auto-run Reality Check"
                  class={["switch", { on: props.autoRealityCheck ?? true }]}
                  onclick={() => props.onSetAutoRealityCheck?.(!(props.autoRealityCheck ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><Sparkles size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Check code symbols in Reality Check</span>
                    <span class="row-desc">Builds a bounded lazy index (skipped over 15,000 files).</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.realityCheckSymbols ?? false}
                  aria-label="Check code symbols in Reality Check"
                  class={["switch", { on: props.realityCheckSymbols ?? false }]}
                  onclick={() => props.onSetRealityCheckSymbols?.(!(props.realityCheckSymbols ?? false))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><Layers size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Group versioned filenames</span>
                    <span class="row-desc">Stack plan.md, plan-v2.md, and plan-final.md in one thread.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.groupStacks ?? true}
                  aria-label="Group versioned filenames"
                  class={["switch", { on: props.groupStacks ?? true }]}
                  onclick={() => props.onSetGroupStacks?.(!(props.groupStacks ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            </div>
          </div>

        {:else if activeCategory === "editor"}
          <div class="group-block">
            <div class="group-label">Editing &amp; Input</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><SquarePen size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">External editor</span>
                    <span class="row-desc">Used by Open in editor toolbar action.</span>
                  </div>
                </div>
                <select
                  class="editor-select"
                  aria-label="Editor application"
                  value={props.editorCommand}
                  onchange={(e) => props.onSetEditor((e.currentTarget as HTMLSelectElement).value)}
                >
                  {#each props.editors as ed (ed.id)}
                    <option value={ed.id}>{ed.label}</option>
                  {/each}
                </select>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-green"><Terminal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Vim keys in editor</span>
                    <span class="row-desc">Loads @replit/codemirror-vim only when enabled.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.vimMode}
                  aria-label="Vim keys in editor"
                  class={["switch", { on: props.vimMode }]}
                  onclick={() => props.onSetVimMode(!props.vimMode)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><SlidersHorizontal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Tab width</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Tab width">
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.editorTabSize ?? 2) === 2 }]}
                    onclick={() => props.onSetEditorTabSize?.(2)}
                  >
                    2 spaces
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.editorTabSize ?? 2) === 4 }]}
                    onclick={() => props.onSetEditorTabSize?.(4)}
                  >
                    4 spaces
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><FileText size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Word wrap in editor</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.editorWordWrap ?? true}
                  aria-label="Word wrap in editor"
                  class={["switch", { on: props.editorWordWrap ?? true }]}
                  onclick={() => props.onSetEditorWordWrap?.(!(props.editorWordWrap ?? true))}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><Columns2 size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Open live preview when editing</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.editorDefaultPreview}
                  aria-label="Open live preview when editing"
                  class={["switch", { on: props.editorDefaultPreview }]}
                  onclick={() => props.onSetEditorDefaultPreview(!props.editorDefaultPreview)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><CheckSquare size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Interactive task checkboxes</span>
                    <span class="row-desc">Clicking a checkbox updates that line safely with hash verification.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.interactiveCheckboxes}
                  aria-label="Interactive task checkboxes"
                  class={["switch", { on: props.interactiveCheckboxes }]}
                  onclick={() => props.onSetInteractiveCheckboxes(!props.interactiveCheckboxes)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            </div>
          </div>

        {:else if activeCategory === "folders"}
          <div class="group-block">
            <div class="group-label-row">
              <span class="group-label">Watched folders ({props.projects.length})</span>
              <div class="folder-actions">
                {#if props.hasClaudePlans && !props.claudePlansAdded}
                  <button type="button" class="btn-small" onclick={props.onAddClaudePlans}>
                    Watch ~/.claude/plans
                  </button>
                {/if}
                <button
                  type="button"
                  class="btn-small"
                  disabled={props.importDiscovering}
                  onclick={props.onImportProjects}
                >
                  Import projects…
                </button>
                <button type="button" class="btn-small btn-accent" onclick={props.onAddFolder}>
                  Add folder
                </button>
              </div>
            </div>

            <div class="settings-card">
              {#if props.projects.length === 0}
                <div class="card-empty">No watched folders yet. Add a project folder to begin.</div>
              {:else}
                {#each props.projects as project (project.id)}
                  <div class="card-row">
                    <div class="row-left">
                      <span class="tile tile-blue"><Folder size={14} strokeWidth={1.9} /></span>
                      <div class="row-text">
                        <span class="row-title">{project.name}</span>
                        <span class="row-desc">
                          {project.totalCount} files{project.muted ? " · Muted" : ""}
                        </span>
                      </div>
                    </div>
                    <div class="folder-row-btns">
                      <button
                        type="button"
                        class="step-btn"
                        aria-label={project.muted ? "Unmute folder" : "Mute folder"}
                        title={project.muted ? "Unmute folder" : "Mute folder"}
                        onclick={() => props.onToggleMute(project)}
                      >
                        {#if project.muted}
                          <BellOff size={15} strokeWidth={1.75} />
                        {:else}
                          <Bell size={15} strokeWidth={1.75} />
                        {/if}
                      </button>
                      <button
                        type="button"
                        class="step-btn"
                        aria-label="Remove folder"
                        title="Remove from app (never deletes files)"
                        onclick={() => props.onRemoveProject(project)}
                      >
                        <X size={15} strokeWidth={1.75} />
                      </button>
                    </div>
                  </div>
                {/each}
              {/if}
            </div>
          </div>

        {:else if activeCategory === "history"}
          <div class="group-block">
            <div class="group-label">Version History</div>
            {#if !props.historyStatus.healthy}
              <div class="history-alert" role="alert">
                <TriangleAlert size={16} strokeWidth={1.75} />
                <span>
                  {props.historyStatus.errorMessage ??
                    "Version history is paused because its database could not be opened."}
                </span>
              </div>
            {/if}
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><History size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Keep version history</span>
                    <span class="row-desc">Changes made while closed appear as one version at next launch.</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.historyStatus.enabled}
                  disabled={props.historyBusy || !props.historyStatus.healthy}
                  aria-label="Keep version history"
                  class={["switch", { on: props.historyStatus.enabled }]}
                  onclick={() => props.onToggleHistoryEnabled(!props.historyStatus.enabled)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-red"><Trash2 size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Stored snapshots</span>
                    <span class="row-desc">
                      {props.historyStatus.totalVersions} versions · {formatBytes(props.historyStatus.totalBytes)} compressed
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  class="btn-small btn-danger"
                  disabled={props.historyBusy ||
                    !props.historyStatus.healthy ||
                    props.historyStatus.totalVersions === 0}
                  onclick={props.onDeleteAllHistory}
                >
                  Delete all
                </button>
              </div>
            </div>
          </div>

        {:else if activeCategory === "cli"}
          <div class="group-block">
            <div class="group-label-row">
              <span class="group-label">Local IPC &amp; CLI</span>
              <button
                type="button"
                class="btn-small"
                disabled={props.cliBusy}
                onclick={() => props.onRefreshCliStatus?.()}
              >
                Refresh
              </button>
            </div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><Terminal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">
                      {props.cliStatus?.running ? "IPC socket active" : "IPC socket offline"}
                    </span>
                    <span class="row-desc">
                      {props.cliStatus
                        ? `${props.cliStatus.transport} · ${props.cliStatus.activeReviews} waiting review(s) · zero network ports`
                        : "Local authenticated Unix socket (0700/0600, 256-bit token)."}
                    </span>
                  </div>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><Terminal size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Install <code>unskim</code> command</span>
                    <span class="row-desc">
                      {#if props.cliStatus?.cliInstalled}
                        Installed at {props.cliStatus.installPath}
                      {:else if props.cliStatus?.bundledCliFound}
                        Creates symlink at {props.cliStatus.installPath} (never edits shell rc files).
                      {:else}
                        {IS_WINDOWS
                          ? `Reinstall Unskim via Setup.exe (installs ${CLI_INSTALL_LABEL}) to enable one-click setup.`
                          : "Replace /Applications/Unskim.app with the latest release build (or run cargo build -p md-cli in dev) to enable one-click install."}
                      {/if}
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  class="btn-small btn-accent"
                  disabled={props.cliBusy || !props.cliStatus?.bundledCliFound}
                  onclick={() => props.onInstallCli?.()}
                >
                  {props.cliStatus?.cliInstalled ? "Re-link" : "Install…"}
                </button>
              </div>
            </div>
            {#if props.cliNotice}
              <p class="row-desc" role="status">{props.cliNotice}</p>
            {/if}
          </div>

          <div class="group-block">
            <div class="group-label">Agent Hook Recipes</div>
            <div class="settings-card">
              <div class="cli-snippet-block">
                <div class="cli-snippet-head">
                  <span class="row-title">Claude Code (<code>~/.claude/settings.json</code>)</span>
                  <button type="button" class="btn-small" onclick={() => copySnippet(CLAUDE_HOOK_SNIPPET)}>
                    Copy
                  </button>
                </div>
                <pre class="cli-snippet-pre">{CLAUDE_HOOK_SNIPPET}</pre>
              </div>
              <div class="cli-snippet-block">
                <div class="cli-snippet-head">
                  <span class="row-title">Codex CLI (<code>~/.codex/config.toml</code>)</span>
                  <button type="button" class="btn-small" onclick={() => copySnippet(CODEX_HOOK_SNIPPET)}>
                    Copy
                  </button>
                </div>
                <pre class="cli-snippet-pre">{CODEX_HOOK_SNIPPET}</pre>
              </div>
              <div class="cli-snippet-block">
                <div class="cli-snippet-head">
                  <span class="row-title">Cursor (<code>~/.cursor/hooks.json</code>)</span>
                  <button type="button" class="btn-small" onclick={() => copySnippet(CURSOR_HOOK_SNIPPET)}>
                    Copy
                  </button>
                </div>
                <pre class="cli-snippet-pre">{CURSOR_HOOK_SNIPPET}</pre>
              </div>
            </div>
          </div>

        {:else if activeCategory === "shortcuts"}
          <div class="group-block">
            <div class="group-label">Keyboard Shortcuts</div>
            <div class="settings-card">
              {#each SHORTCUTS as s (s.keys)}
                <div class="card-row shortcut-row">
                  <span class="row-title">{s.desc}</span>
                  <kbd class="kbd-badge">{s.keys}</kbd>
                </div>
              {/each}
            </div>
          </div>

        {:else if activeCategory === "advanced"}
          <div class="group-block">
            <div class="group-label">Motion &amp; Refresh Rate</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-teal"><Gauge size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Frame rate cap</span>
                    <span class="row-desc">Capped at 60 Hz by default. Choose 120 Hz for ProMotion displays.</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Frame rate cap">
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.refreshRateCap ?? 60) === 60 }]}
                    onclick={() => props.onSetRefreshRateCap?.(60)}
                  >
                    60 Hz
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.refreshRateCap ?? 60) === 120 }]}
                    onclick={() => props.onSetRefreshRateCap?.(120)}
                  >
                    120 Hz
                  </button>
                </div>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-indigo"><Sparkles size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Animations</span>
                    <span class="row-desc">Override {REDUCE_MOTION_NAME} inside Unskim.</span>
                  </div>
                </div>
                <div class="segmented" role="group" aria-label="Animations">
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.reduceMotionOverride ?? "system") === "system" }]}
                    onclick={() => props.onSetReduceMotionOverride?.("system")}
                  >
                    System
                  </button>
                  <button
                    type="button"
                    class={["seg-opt", { active: (props.reduceMotionOverride ?? "system") === "reduce" }]}
                    onclick={() => props.onSetReduceMotionOverride?.("reduce")}
                  >
                    Reduce
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Diagnostics &amp; Reset</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-purple"><Gauge size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Performance overlay</span>
                    <span class="row-desc">Show live frame timing readout (⌘⇧D).</span>
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={props.perfOverlayOpen}
                  aria-label="Performance overlay"
                  class={["switch", { on: props.perfOverlayOpen }]}
                  onclick={() => props.onTogglePerfOverlay(!props.perfOverlayOpen)}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><BookOpen size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Interactive Guide</span>
                    <span class="row-desc">Walk through every feature with real UI screenshots.</span>
                  </div>
                </div>
                <button type="button" class="btn-small" onclick={props.onOpenGuide}>
                  Open Guide
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><RotateCcw size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Reset layout widths</span>
                    <span class="row-desc">Restore sidebar, file list, drawer, and pane widths.</span>
                  </div>
                </div>
                <button type="button" class="btn-small" onclick={props.onResetLayout}>
                  Reset widths
                </button>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-red"><Wrench size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Reset interface preferences</span>
                    <span class="row-desc">Restore default theme, toggles, and reading options.</span>
                  </div>
                </div>
                <button type="button" class="btn-small btn-danger" onclick={props.onResetAllUiPrefs}>
                  Reset prefs
                </button>
              </div>
            </div>
          </div>

        {:else if activeCategory === "about"}
          <div class="group-block">
            <div class="settings-card about-hero-card">
              <img
                class="about-logo"
                src={resolveUiAppIcon(isWindowsPlatform(), props.isDark)}
                alt="Unskim"
                width="48"
                height="48"
              />
              <div class="about-hero-text">
                <div class="about-title-row">
                  <span class="about-app-name">Unskim</span>
                  <span class="about-version-badge">v{APP_VERSION}</span>
                </div>
                <p class="about-tagline">
                  Local-first desktop inbox for Markdown files written by coding agents.
                </p>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Developer &amp; License</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-blue"><Sparkles size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Developer</span>
                    <span class="row-desc">Created and maintained independently.</span>
                  </div>
                </div>
                <span class="about-meta-value">yrxKush</span>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-green"><FileText size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">License</span>
                    <span class="row-desc">Copyright (c) 2026 yrxkush. Free and open-source software.</span>
                  </div>
                </div>
                <span class="about-meta-value">MIT License</span>
              </div>

              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-gray"><Gauge size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Platform</span>
                    <span class="row-desc">Offline desktop build with zero network calls or telemetry.</span>
                  </div>
                </div>
                <span class="about-meta-value">{IS_WINDOWS ? "Windows" : "macOS"}</span>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Built &amp; Maintained</div>
            <div class="settings-card">
              <div class="about-prose-block">
                <p>
                  Built with Tauri 2, a Rust core (<code>md-core</code> and the
                  <code>unskim</code> CLI), Svelte 5, and TypeScript. Every Markdown document
                  is treated as untrusted input, rendered locally, and never modified unless
                  you explicitly press Save or confirm Restore.
                </p>
                <p>
                  Maintained with semantic versioning (<code>MAJOR.MINOR.PATCH</code>).
                  macOS (<code>.dmg</code>) and Windows (<code>-setup.exe</code>) installers
                  are built automatically via GitHub Actions on every update.
                </p>
              </div>
            </div>
          </div>

          <div class="group-block">
            <div class="group-label">Support &amp; Feedback</div>
            <div class="settings-card">
              <div class="card-row">
                <div class="row-left">
                  <span class="tile tile-orange"><TriangleAlert size={14} strokeWidth={1.9} /></span>
                  <div class="row-text">
                    <span class="row-title">Report bugs &amp; glitches</span>
                    <span class="row-desc">
                      Placeholder link — support website URL will be added here later.
                    </span>
                  </div>
                </div>
                <a
                  href="#support-placeholder"
                  class="about-placeholder-link"
                  aria-disabled="true"
                  onclick={(e) => e.preventDefault()}
                >
                  support.example.com/unskim
                </a>
              </div>
            </div>
          </div>
        {/if}
      </div>
    </section>
  </div>
</div>

<style>
  .settings-backdrop {
    position: fixed;
    inset: 0;
    z-index: 100;
    background: rgba(0, 0, 0, 0.42);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .settings-window {
    width: min(880px, calc(100vw - 48px));
    height: min(560px, calc(100vh - 48px));
    background: var(--reader);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.36);
    display: flex;
    overflow: hidden;
  }

  .settings-rail {
    width: 204px;
    flex-shrink: 0;
    background: var(--sidebar);
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    padding: 12px 10px;
    gap: 8px;
  }

  .rail-header {
    padding: 4px 10px 6px;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .rail-logo {
    width: 20px;
    height: 20px;
    flex-shrink: 0;
    display: block;
  }

  .rail-app-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }

  .rail-nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow-y: auto;
  }

  .rail-sep {
    height: 1px;
    background: var(--line);
    margin: 8px 8px;
  }

  .rail-item {
    appearance: none;
    height: 30px;
    padding: 0 10px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    text-align: left;
  }

  .rail-item:hover:not(.active) {
    background: var(--selected);
  }

  .rail-item.active {
    background: #0a5fd1;
    color: #ffffff;
  }

  .rail-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    opacity: 0.9;
  }

  .settings-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
  }

  .content-header {
    height: 52px;
    padding: 0 20px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .content-header-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .history-pills {
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    overflow: hidden;
  }

  .nav-arrow-btn {
    appearance: none;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .nav-arrow-btn + .nav-arrow-btn {
    border-left: 1px solid var(--line);
  }

  .nav-arrow-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .nav-arrow-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .content-title {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
  }

  .close-btn {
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

  .close-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .content-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 24px 24px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .group-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .group-label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .group-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    padding-left: 2px;
  }

  .settings-card {
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--list);
    overflow: hidden;
  }

  .card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 10px 14px;
    min-height: 44px;
  }

  .card-row + .card-row {
    border-top: 1px solid var(--line);
  }

  .card-row.muted {
    opacity: 0.52;
  }

  .card-empty {
    padding: 16px 14px;
    font-size: 13px;
    color: var(--muted);
  }

  .row-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex: 1;
  }

  .row-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .row-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text);
  }

  .row-desc {
    font-size: 11px;
    color: var(--muted);
  }

  .tile {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tile-blue { background: #2b7de9; }
  .tile-indigo { background: #5856d6; }
  .tile-teal { background: #1d9a8c; }
  .tile-green { background: #34a853; }
  .tile-orange { background: #e67e22; }
  .tile-red { background: #d94646; }
  .tile-purple { background: #8e5ce6; }
  .tile-gray { background: #6e6e73; }

  .switch {
    position: relative;
    appearance: none;
    width: 36px;
    height: 20px;
    padding: 2px;
    border: 0;
    border-radius: 10px;
    background: var(--line);
    cursor: pointer;
    flex-shrink: 0;
    transition: background-color 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .switch.on {
    background: #0a5fd1;
  }

  .switch:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .switch-thumb {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 8px;
    background: #ffffff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22);
    transform: translateX(0);
    transition: transform 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .switch.on .switch-thumb {
    transform: translateX(16px);
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    flex-shrink: 0;
  }

  .theme-picker-row {
    flex-direction: column;
    align-items: stretch;
    gap: 12px;
  }

  .theme-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }

  .theme-swatch-btn {
    appearance: none;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    font-family: var(--ui-font);
    font-size: 12px;
    text-align: left;
  }

  .theme-swatch-btn:hover {
    border-color: var(--muted);
  }

  .theme-swatch-btn.active {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }

  .theme-swatch-preview {
    position: relative;
    width: 24px;
    height: 18px;
    flex-shrink: 0;
    border-radius: 4px;
    border: 1px solid rgba(128, 128, 128, 0.25);
    overflow: hidden;
  }

  .swatch-rail {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 8px;
  }

  .swatch-dot {
    position: absolute;
    right: 3px;
    top: 3px;
    width: 4px;
    height: 4px;
    border-radius: 50%;
  }

  .swatch-bar {
    position: absolute;
    left: 11px;
    right: 3px;
    bottom: 4px;
    height: 2px;
    border-radius: 1px;
    opacity: 0.7;
  }

  .theme-swatch-label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .seg-opt {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    padding: 4px 8px;
    border-radius: 4px;
    cursor: pointer;
    white-space: nowrap;
  }

  .seg-opt.active {
    background: var(--selected);
    color: var(--text);
    font-weight: 500;
  }

  .seg-opt:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .stepper {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    padding: 0 4px;
    height: 28px;
  }

  .stepper-value {
    min-width: 38px;
    text-align: center;
    font-family: var(--mono-font);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .step-btn {
    appearance: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .step-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .step-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .slider-control {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .slider-control input[type="range"] {
    width: 140px;
    accent-color: var(--accent);
  }

  .slider-value {
    min-width: 36px;
    text-align: right;
    font-family: var(--mono-font);
    font-size: 12px;
    color: var(--muted);
  }

  .editor-select {
    height: 28px;
    padding: 0 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
  }

  .folder-actions,
  .folder-row-btns {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .btn-small {
    appearance: none;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .btn-small:hover:not(:disabled) {
    background: var(--selected);
  }

  .btn-small:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .btn-accent {
    border-color: #0a5fd1;
    background: #0a5fd1;
    color: #ffffff;
  }

  .btn-accent:hover:not(:disabled) {
    filter: brightness(0.95);
    background: #0a5fd1;
  }

  .btn-danger {
    color: #d94646;
  }

  .history-alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--diff-del);
    font-size: 12px;
  }

  .shortcut-row {
    min-height: 36px;
    padding: 6px 14px;
  }

  .cli-snippet-block {
    padding: 10px 14px;
    border-bottom: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .cli-snippet-block:last-child {
    border-bottom: 0;
  }

  .cli-snippet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .cli-snippet-pre {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--mono-font);
    font-size: 11px;
    line-height: 1.45;
    overflow-x: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .kbd-badge {
    font-family: var(--mono-font);
    font-size: 11px;
    padding: 2px 8px;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--reader);
    color: var(--muted);
    white-space: nowrap;
  }

  .about-hero-card {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px 18px;
  }

  .about-logo {
    width: 48px;
    height: 48px;
    border-radius: 10px;
    flex-shrink: 0;
    display: block;
  }

  .about-hero-text {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .about-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .about-app-name {
    font-size: 18px;
    font-weight: 600;
    color: var(--text);
  }

  .about-version-badge {
    font-family: var(--mono-font);
    font-size: 11px;
    font-weight: 500;
    padding: 2px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--muted);
  }

  .about-tagline {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
  }

  .about-meta-value {
    font-size: 12px;
    font-weight: 500;
    color: var(--text);
    white-space: nowrap;
  }

  .about-prose-block {
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text);
  }

  .about-prose-block p {
    margin: 0;
  }

  .about-prose-block code {
    font-family: var(--mono-font);
    font-size: 11.5px;
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--reader);
    border: 1px solid var(--line);
    white-space: nowrap;
  }

  .about-placeholder-link {
    font-size: 12px;
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
    white-space: nowrap;
    cursor: default;
    opacity: 0.85;
  }

  .about-placeholder-link:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 4px;
  }
</style>
