<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { flushSync, onMount, tick } from "svelte";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import Files from "@lucide/svelte/icons/files";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import FolderTree from "@lucide/svelte/icons/folder-tree";
  import Inbox from "@lucide/svelte/icons/inbox";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import Minus from "@lucide/svelte/icons/minus";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import X from "@lucide/svelte/icons/x";
  import ChangesTimeline from "$lib/ChangesTimeline.svelte";
  import CompareView from "$lib/CompareView.svelte";
  import DocumentPane from "$lib/DocumentPane.svelte";
  import Guide from "$lib/Guide.svelte";
  import ImportFoldersModal from "$lib/ImportFoldersModal.svelte";
  import ImportProgressToast from "$lib/ImportProgressToast.svelte";
  import PaneNavigator from "$lib/PaneNavigator.svelte";
  import PerfOverlay from "$lib/PerfOverlay.svelte";
  import SettingsModal from "$lib/SettingsModal.svelte";
  import TagsModal from "$lib/TagsModal.svelte";
  import TaskView from "$lib/TaskView.svelte";
  import ToolbarToggle from "$lib/ToolbarToggle.svelte";
  import TiledStrip, { type TiledHeaderContext } from "$lib/TiledStrip.svelte";
  import Tooltip from "$lib/Tooltip.svelte";
  import VirtualList, { type FileDragState } from "$lib/VirtualList.svelte";
  import {
    createAutoHideSidebar,
    isDrawerOverlayShown,
    type AutoHideSidebarController,
    type DrawerState,
  } from "$lib/autoHideSidebar";
  import { isWindowsPlatform, resolveUiAppIcon } from "$lib/appIcon";
  import { IS_WINDOWS, formatShortcut } from "$lib/platform";
  import WindowControls from "$lib/WindowControls.svelte";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import { extractPlainLines, paneFolderLabel } from "$lib/previewText";
  import {
    SPRING_SHEET,
    isSpringSettled,
    prefersReducedMotion,
    scheduleSpringTask,
    setTargetMaxHz,
    stepSpring,
    type RefreshRateCap,
    type Spring,
  } from "$lib/spring";
  import { isDarkTheme, isThemePref, type ThemePref } from "$lib/themes";
  import {
    isNativeMenuOpen,
    resetNativeMenuOpenState,
    showFileListMenu,
    showPaneNavigatorMenu,
    showPaneToolbarMenu,
    showProjectMenu,
    showReaderMenu,
    showShareMenu,
    showSidebarMenu,
  } from "$lib/contextMenus";
  import type {
    AppearanceCapabilities,
    ActiveReviewInfo,
    AppSettings,
    CliStatusInfo,
    CommentRow,
    ComparePayload,
    DemoState,
    DiscoverProjectsResponse,
    DocFont,
    DocumentDiff,
    DocumentPaneState,
    EditableSource,
    ExternalUrlInfo,
    FileEventPayload,
    FileHistoryPayload,
    FileRow,
    HistoryStatus,
    ImportProgressPayload,
    IndexedFileChangedPayload,
    IndexedOpenResult,
    IndexedReloadResult,
    LastFileMeta,
    LineWidth,
    OpenPanesState,
    PendingStartup,
    ProjectSummary,
    ProvenanceRecord,
    RealityReport,
    ReloadResult,
    RenderedDocument,
    RestoreResult,
    RevertHunkResponse,
    RowDensity,
    SaveFileResponse,
    SearchHit,
    SectionDiffReport,
    SidebarStyle,
    SortMode,
    TimelineEntry,
  } from "$lib/types";

  type ViewMode = "inbox" | "all" | number;
  type SurfaceMode = "solid" | "translucent";
  type TranslucentArea = "full" | "sidebars" | "document";

  const MIN_BLUR_RADIUS = 1;
  const MAX_BLUR_RADIUS = 64;
  const DEFAULT_BLUR_RADIUS = 20;
  const MIN_BG_OPACITY = 55;
  const MAX_BG_OPACITY = 100;
  const DEFAULT_BG_OPACITY = 80;

  const MIN_FONT_SIZE = 13;
  const MAX_FONT_SIZE = 50;
  const DEFAULT_FONT_SIZE = 17;
  const MIN_SIDEBAR_WIDTH = 160;
  const MAX_SIDEBAR_WIDTH = 280;
  const DEFAULT_SIDEBAR_WIDTH = 200;
  const MIN_LIST_WIDTH = 240;
  const MAX_LIST_WIDTH = 400;
  const DEFAULT_LIST_WIDTH = 280;
  const MIN_DRAWER_WIDTH = 240;
  const MAX_DRAWER_WIDTH = 480;
  const DEFAULT_DRAWER_WIDTH = 290;
  const MIN_DRAWER_PROJECTS_HEIGHT = 120;
  const MAX_DRAWER_PROJECTS_HEIGHT = 440;
  const DEFAULT_DRAWER_PROJECTS_HEIGHT = 228;
  const NARROW_BREAKPOINT = 900;
  const MAX_OPEN_PANES = 15;
  const UI_PREFS_KEY = "ui-prefs-v1";
  const GUIDE_SEEN_KEY = "guide-seen-v1";
  const SAFE_DATA_URI = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/;
  const ALLOWED_LINK_SCHEME = /^(https?:\/\/|mailto:)/i;
  const MAX_TOTAL_IMAGE_BYTES = 20 * 1024 * 1024;
  const COMPARE_CHUNK_LIMIT = 400;

  const EDITORS = [
    { id: "default", label: "Default" },
    { id: "code", label: "VS Code" },
    { id: "cursor", label: "Cursor" },
    { id: "zed", label: "Zed" },
    { id: "subl", label: "Sublime" },
  ] as const;

  let projects = $state<ProjectSummary[]>([]);
  let inboxFiles = $state<FileRow[]>([]);
  let timelineEntries = $state<TimelineEntry[]>([]);
  let allFiles = $state<FileRow[]>([]);
  let projectFiles = $state<FileRow[]>([]);
  let viewMode = $state<ViewMode>("inbox");
  let selectedIndex = $state(0);
  let selectedFileIds = $state<number[]>([]);
  let selectionAnchorIndex = $state<number | null>(null);
  let fileDragState = $state<FileDragState>({
    active: false,
    count: 0,
    overReader: false,
  });

  function handleDropOpenFiles(fileIds: number[]): void {
    const unique = Array.from(new Set(fileIds));
    if (unique.length === 0) return;
    if (autoHideSidebar && !drawerPinned) {
      autoHideCtrl?.hideNow(true);
    }
    if (unique.length === 1) {
      void openFileInPane(unique[0], panes.length === 0 ? "replace" : "beside");
    } else {
      void openMultipleInSplit(unique);
    }
  }

  // Multi-file pane state (max 15)
  let panes = $state<DocumentPaneState[]>([]);
  let focusedPaneId = $state<string | null>(null);
  let minimizedPaneIds = $state<string[]>([]);
  let maximizedPaneId = $state<string | null>(null);
  let visiblePaneIds = $state<string[]>([]);
  let taskViewOpen = $state(false);
  let taskViewMounted = $state(false);
  let taskViewMorphing = $state(false);
  let taskViewReturnPaneId = $state<string | null>(null);
  let panesSameWidth = $state(false);
  let tiledStripRef = $state<{
    centerPane: (id: string, instant?: boolean) => void;
    focusItem: (id: string) => void;
    focusItemInstant: (id: string) => void;
    getCardRect: (id: string) => DOMRect | null;
    getCardEl: (id: string) => HTMLElement | null;
    getStageRect: () => DOMRect | null;
    setFlightMode: (active: boolean) => void;
    clearAllFlightStyles: () => void;
    reloadWidthPrefs: () => void;
  } | null>(null);
  let taskViewRef = $state<{
    getTileRects: () => Map<string, DOMRect>;
    getTileEl: (paneId: string) => HTMLElement | null;
    setFlightInteractive: (interactive: boolean) => void;
    clearAllFlightStyles: () => void;
  } | null>(null);
  let navWrapEl = $state<HTMLDivElement | null>(null);

  interface TaskMorphPair {
    paneId: string;
    cardEl: HTMLElement | null;
    tileEl: HTMLElement | null;
    matched: boolean;
    dx: number;
    dy: number;
    targetScale: number;
    clipBottom: number;
  }

  interface ActiveTaskMorph {
    spring: Spring;
    target: number;
    pairs: TaskMorphPair[];
  }

  let taskMorph: ActiveTaskMorph | null = null;
  let stopTaskMorphLoop: (() => void) | null = null;
  let paneCounter = 0;
  let docRenderKey = $state(0);
  let stripHostEl = $state<HTMLDivElement | null>(null);
  let stripRootEl = $derived<HTMLElement | null>(
    stripHostEl?.querySelector<HTMLElement>(".cards-stage") ?? null,
  );
  let paneNotice = $state<string | null>(null);
  let globalError = $state<string | null>(null);
  let copiedFeedback = $state(false);
  let dragActive = $state(false);
  let hasClaudePlans = $state(false);

  // Persisted core settings (SQLite single source of truth)
  let sidebarWidth = $state(DEFAULT_SIDEBAR_WIDTH);
  let fontSize = $state(DEFAULT_FONT_SIZE);
  let sameTextSize = $state(true);
  let editorCommand = $state("default");
  let autoHideSidebar = $state(false);
  let sidebarStyle = $state<SidebarStyle>("classic");
  let rowDensity = $state<RowDensity>("comfortable");
  let showPaneNavigator = $state(true);
  let sortBy = $state<SortMode>("date");
  let docFont = $state<DocFont>("serif");
  let lineWidth = $state<LineWidth>(72);

  // Local appearance prefs
  let listWidth = $state(DEFAULT_LIST_WIDTH);
  let drawerWidth = $state(DEFAULT_DRAWER_WIDTH);
  let drawerProjectsHeight = $state(DEFAULT_DRAWER_PROJECTS_HEIGHT);
  let sidebarOpen = $state(true);
  let drawerPinned = $state(false);
  let drawerState = $state<DrawerState>("hidden");
  let sidebarEl = $state<HTMLElement | null>(null);
  let autoHideCtrl: AutoHideSidebarController | null = null;
  let isNarrow = $state(false);
  let theme = $state<ThemePref>("system");
  let systemIsDark = $state(false);
  let resolvedIsDark = $derived(isDarkTheme(theme, systemIsDark));
  let appIconSrc = $derived(
    resolveUiAppIcon(isWindowsPlatform(), resolvedIsDark),
  );
  let vimMode = $state(false);
  let defaultView = $state<"inbox" | "all">("inbox");
  let restoreOpenPanesPref = $state(true);
  let refreshRateCap = $state<RefreshRateCap>(60);
  let reduceMotionOverride = $state<"system" | "reduce">("system");
  let docLineHeight = $state(1.6);
  let paragraphSpacing = $state(16);
  let codeWordWrap = $state(true);
  let preferredDiffMode = $state<"auto" | "lines" | "split" | "sections">("auto");
  let editorTabSize = $state<2 | 4>(2);
  let editorWordWrap = $state(true);
  let showStatsFooter = $state(true);
  let confirmCloseMultiple = $state(true);
  let autoOpenOutline = $state(false);
  let defaultDiffView = $state(true);
  let expandFrontMatter = $state(false);
  let editorDefaultPreview = $state(true);
  let interactiveCheckboxes = $state(true);
  let showProvenanceBar = $state(true);
  let autoRealityCheck = $state(true);
  let realityCheckSymbols = $state(false);
  let groupStacks = $state(true);
  let listFilter = $state<"all" | "decision" | "fyi" | "pinned" | "archived">("all");
  let activeTagFilter = $state<string | null>(null);
  let allTags = $state<string[]>([]);
  let tagsModalFile = $state<{ fileId: number; fileName: string; tags: string[] } | null>(null);
  let cliStatus = $state<CliStatusInfo | null>(null);
  let cliBusy = $state(false);
  let cliNotice = $state<string | null>(null);
  let surface = $state<SurfaceMode>("solid");
  let translucentArea = $state<TranslucentArea>("sidebars");
  let blurRadius = $state(DEFAULT_BLUR_RADIUS);
  let bgOpacity = $state(DEFAULT_BG_OPACITY);
  let blurAvailable = $state(true);
  let reduceTransparency = $state(false);

  let effectiveSurface = $derived<SurfaceMode>(
    reduceTransparency ? "solid" : surface,
  );
  let sidebarTranslucent = $derived(
    effectiveSurface === "translucent" &&
      (translucentArea === "full" || translucentArea === "sidebars"),
  );
  let listTranslucent = $derived(
    effectiveSurface === "translucent" &&
      (translucentArea === "full" || translucentArea === "sidebars"),
  );
  let readerTranslucent = $derived(
    effectiveSurface === "translucent" &&
      (translucentArea === "full" || translucentArea === "document"),
  );
  let surfaceControlsDisabled = $derived(effectiveSurface === "solid");
  let sidebarOverlayActive = $derived(autoHideSidebar && !drawerPinned);
  let drawerDockedVisible = $derived(
    autoHideSidebar ? drawerPinned : sidebarStyle === "combined" && sidebarOpen,
  );
  let sidebarDockedVisible = $derived(
    !autoHideSidebar && sidebarStyle === "classic" && sidebarOpen,
  );
  let listDockedVisible = $derived(
    !autoHideSidebar && sidebarStyle === "classic",
  );
  let drawerOverlayShown = $derived(
    sidebarOverlayActive && isDrawerOverlayShown(drawerState),
  );
  let drawerTranslucent = $derived(sidebarTranslucent || listTranslucent);
  let sidebarHiddenControls = $derived(
    !sidebarDockedVisible && !drawerDockedVisible,
  );
  let readerHasSidebarToggle = $derived(
    sidebarOverlayActive ||
      (!sidebarDockedVisible && !listDockedVisible && !drawerDockedVisible),
  );
  let readerNeedsTrafficInset = $derived(!IS_WINDOWS && readerHasSidebarToggle);

  // Modals / overlays
  let settingsOpen = $state(false);
  let guideOpen = $state(false);
  let perfOverlayOpen = $state(false);
  let importDiscovery = $state<DiscoverProjectsResponse | null>(null);
  let importDiscovering = $state(false);
  let importConfirmBusy = $state(false);
  let importProgress = $state<ImportProgressPayload | null>(null);
  let demoState = $state<DemoState>({
    exists: false,
    edited: false,
    projectId: null,
    fileId: null,
  });
  let demoBusy = $state(false);
  let paletteOpen = $state(false);
  let paletteMode = $state<"search" | "files">("search");
  let focusMode = $state(false);
  let paletteQuery = $state("");
  let paletteHits = $state<SearchHit[]>([]);
  let paletteIndex = $state(0);
  let paletteInputEl = $state<HTMLInputElement | null>(null);
  let paletteSeq = 0;
  let paletteTimer: ReturnType<typeof setTimeout> | null = null;
  let resizingCol = $state<
    "sidebar" | "list" | "drawerWidth" | "drawerProjects" | null
  >(null);

  let pendingUrl = $state<string | null>(null);
  let pendingUrlHost = $state<string | null>(null);
  let pendingUrlHasUserinfo = $state(false);
  let linkError = $state<string | null>(null);
  let lastFocusedLink: HTMLAnchorElement | null = null;
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);

  let pendingDiscard = $state<{
    title: string;
    message: string;
    confirmLabel: string;
    onConfirm: () => void;
  } | null>(null);
  let discardCancelBtnEl = $state<HTMLButtonElement | null>(null);

  // Version history & compare view
  let historyStatus = $state<HistoryStatus>({
    enabled: true,
    healthy: true,
    errorMessage: null,
    totalVersions: 0,
    totalBytes: 0,
  });
  let historyBusy = $state(false);
  let confirmDeleteAllHistory = $state(false);
  let deleteAllCancelBtnEl = $state<HTMLButtonElement | null>(null);
  let compareOpen = $state(false);
  let compareLoading = $state(false);
  let compareFileId = $state<number | null>(null);
  let compareFileName = $state("");
  let compareHistory = $state<FileHistoryPayload | null>(null);
  let comparePayload = $state<ComparePayload | null>(null);
  let compareSelectedIds = $state<number[]>([]);
  let compareBanner = $state<string | null>(null);
  let pendingRecreateRestore = $state<{
    versionId: number;
    expectedHash: string | null;
  } | null>(null);
  let recreateCancelBtnEl = $state<HTMLButtonElement | null>(null);
  let compareSeq = 0;
  let compareRestoredSinceOpen = false;

  // Non-reactive timers/sequence counters
  let listSeq = 0;
  let refreshTimer: ReturnType<typeof setTimeout> | null = null;
  let settingsSaveTimer: ReturnType<typeof setTimeout> | null = null;
  let persistPanesTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;
  const paneOpenSeq = new Map<string, number>();
  const panePreviewSeq = new Map<string, number>();
  const panePreviewTimers = new Map<string, ReturnType<typeof setTimeout>>();
  const paneRenderTokens = new Map<string, number>();

  let baseVisibleFiles = $derived(
    listFilter === "archived"
      ? allFiles.filter((f) => Boolean(f.archived))
      : viewMode === "inbox"
        ? inboxFiles
        : viewMode === "all"
          ? allFiles.filter((f) => !f.archived)
          : projectFiles.filter((f) => !f.archived),
  );
  let decisionCount = $derived(
    (viewMode === "inbox" ? inboxFiles : viewMode === "all" ? allFiles : projectFiles).filter(
      (f) => !f.archived && ((f.triageOverride && f.triageOverride !== "none" ? f.triageOverride : f.triageLevel) === "decision"),
    ).length,
  );
  let visibleFiles = $derived.by(() => {
    let list = baseVisibleFiles;
    if (listFilter === "decision") {
      list = list.filter((f) => (f.triageOverride && f.triageOverride !== "none" ? f.triageOverride : f.triageLevel) === "decision");
    } else if (listFilter === "fyi") {
      list = list.filter((f) => (f.triageOverride && f.triageOverride !== "none" ? f.triageOverride : f.triageLevel) === "fyi");
    } else if (listFilter === "pinned") {
      list = list.filter((f) => Boolean(f.pinned));
    }
    if (activeTagFilter) {
      list = list.filter((f) => Boolean(f.tags?.includes(activeTagFilter!)));
    }
    return list;
  });
  let totalInboxCount = $derived(inboxFiles.length);
  let claudePlansAdded = $derived(
    projects.some((p) => p.name.toLowerCase() === "plans"),
  );
  let activeProject = $derived(
    typeof viewMode === "number"
      ? (projects.find((p) => p.id === viewMode) ?? null)
      : null,
  );
  let listHeaderTitle = $derived(
    viewMode === "inbox"
      ? "Inbox"
      : viewMode === "all"
        ? "All files"
        : (activeProject?.name ?? "Files"),
  );
  let focusedPane = $derived<DocumentPaneState | null>(
    panes.find((p) => p.paneId === focusedPaneId) ?? panes[0] ?? null,
  );
  let displayedFontSize = $derived(
    focusedPane ? effectivePaneFontSize(focusedPane) : fontSize,
  );
  let docFontStack = $derived(
    docFont === "serif"
      ? "Charter, ui-serif, Georgia, serif"
      : '-apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif',
  );

  let modifiedAtByFileId = $derived.by(() => {
    const map: Record<number, number> = {};
    for (const row of allFiles) map[row.id] = row.modifiedAt;
    for (const row of inboxFiles) map[row.id] = row.modifiedAt;
    for (const row of projectFiles) map[row.id] = row.modifiedAt;
    return map;
  });

  let stripObserverRaf: number | null = null;

  function recomputeVisiblePanes(): void {
    if (taskViewOpen || compareOpen) return;
    const host = stripHostEl;
    const stage = host?.querySelector<HTMLElement>(".cards-stage") ?? null;
    if (!stage) {
      if (visiblePaneIds.length > 0) visiblePaneIds = [];
      return;
    }
    const sr = stage.getBoundingClientRect();
    if (sr.width <= 0) return;
    const ids: string[] = [];
    for (const el of stage.querySelectorAll<HTMLElement>(
      ".document-pane[data-pane-id]",
    )) {
      const r = el.getBoundingClientRect();
      const overlap = Math.min(r.right, sr.right) - Math.max(r.left, sr.left);
      if (r.width > 0 && overlap >= Math.min(r.width * 0.25, sr.width * 0.5)) {
        const id = el.dataset.paneId;
        if (id) ids.push(id);
      }
    }
    const same =
      ids.length === visiblePaneIds.length &&
      ids.every((id, i) => id === visiblePaneIds[i]);
    if (!same) {
      visiblePaneIds = ids;
    }
  }

  function scheduleRecomputeVisiblePanes(): void {
    if (typeof requestAnimationFrame !== "function") {
      recomputeVisiblePanes();
      return;
    }
    if (stripObserverRaf !== null) return;
    stripObserverRaf = requestAnimationFrame(() => {
      stripObserverRaf = null;
      recomputeVisiblePanes();
    });
  }

  $effect(() => {
    const _len = panes.length;
    const _order = panes.map((p) => p.paneId).join(",");
    const _min = minimizedPaneIds.join(",");
    const _max = maximizedPaneId;
    const _pinned = drawerPinned;
    const _auto = autoHideSidebar;
    const _task = taskViewOpen;
    const _cmp = compareOpen;
    const host = stripHostEl;
    void _len;
    void _order;
    void _min;
    void _max;
    void _pinned;
    void _auto;
    if (_task || _cmp || !host) return;
    let disposed = false;
    let boundStage: HTMLElement | null = null;
    let ro: ResizeObserver | null = null;
    const onScroll = () => scheduleRecomputeVisiblePanes();

    const bind = () => {
      if (disposed) return;
      const stage = host.querySelector<HTMLElement>(".cards-stage");
      if (stage && stage !== boundStage) {
        boundStage?.removeEventListener("scroll", onScroll);
        ro?.disconnect();
        boundStage = stage;
        stage.addEventListener("scroll", onScroll, { passive: true });
        if (typeof ResizeObserver !== "undefined") {
          ro = new ResizeObserver(() => scheduleRecomputeVisiblePanes());
          ro.observe(stage);
        }
      }
      recomputeVisiblePanes();
    };

    void tick().then(bind);
    scheduleRecomputeVisiblePanes();
    return () => {
      disposed = true;
      boundStage?.removeEventListener("scroll", onScroll);
      ro?.disconnect();
      if (stripObserverRaf !== null) {
        cancelAnimationFrame(stripObserverRaf);
        stripObserverRaf = null;
      }
    };
  });

  $effect(() => {
    if ((taskViewOpen || taskViewMounted) && panes.length < 3) {
      cancelTaskMorph();
      taskViewOpen = false;
      taskViewMounted = false;
      taskViewMorphing = false;
    }
  });

  $effect(() => {
    const live = new Set(panes.map((p) => p.paneId));
    if (visiblePaneIds.some((id) => !live.has(id))) {
      visiblePaneIds = visiblePaneIds.filter((id) => live.has(id));
    }
  });

  $effect(() => {
    const dark = resolvedIsDark;
    const iconHref = appIconSrc;
    if (typeof document !== "undefined") {
      document.documentElement.dataset.theme = theme;
      const favicon = document.getElementById("app-favicon") as HTMLLinkElement | null;
      if (favicon) {
        favicon.href = iconHref;
      }
    }
    void invoke("set_app_icon_theme", { dark }).catch(() => {});
  });

  function isAutoHideSuspended(): boolean {
    return (
      compareOpen ||
      settingsOpen ||
      guideOpen ||
      paletteOpen ||
      taskViewOpen ||
      focusMode
    );
  }

  $effect(() => {
    const enabled = autoHideSidebar;
    const pinned = autoHideSidebar && drawerPinned;
    const suspended = isAutoHideSuspended();
    autoHideCtrl?.sync({ enabled, pinned, suspended });
  });

  $effect(() => {
    if (typeof document === "undefined") return;
    const onUnload = () => {
      void flushPersistOpenPanes();
    };
    window.addEventListener("beforeunload", onUnload);
    return () => window.removeEventListener("beforeunload", onUnload);
  });

  onMount(() => {
    loadUiPrefs();
    viewMode = defaultView;

    autoHideCtrl = createAutoHideSidebar({
      delayMs: 300,
      isMenuOpen: isNativeMenuOpen,
      isSuspended: isAutoHideSuspended,
      getDrawerEl: () => sidebarEl,
      onStateChange: (next) => {
        drawerState = next;
      },
    });
    autoHideCtrl.sync({
      enabled: autoHideSidebar,
      pinned: autoHideSidebar && drawerPinned,
      suspended: isAutoHideSuspended(),
    });

    const onWindowBlur = () => {
      autoHideCtrl?.windowBlur();
    };
    const onDocumentMouseLeave = () => {
      autoHideCtrl?.pointerLeaveWindow();
    };
    const onDocumentPointerDown = (event: PointerEvent) => {
      if (fileDragState.active) return;
      const target = event.target as HTMLElement | null;
      if (event.button === 0 && !target?.closest?.(".file-row")) {
        if (selectedFileIds.length > 0) {
          selectedFileIds = [];
          selectionAnchorIndex = null;
        }
      }
      if (target && sidebarEl?.contains(target)) return;
      if (target?.closest?.("[data-sidebar-toggle]")) return;
      autoHideCtrl?.pointerDownOutside();
    };
    const onVisibilityChange = () => {
      if (document.hidden) {
        autoHideCtrl?.windowBlur();
      }
    };
    window.addEventListener("blur", onWindowBlur);
    document.addEventListener("mouseleave", onDocumentMouseLeave);
    document.addEventListener("pointerdown", onDocumentPointerDown, true);
    document.addEventListener("visibilitychange", onVisibilityChange);

    const syncViewport = () => {
      const nowNarrow = window.innerWidth < NARROW_BREAKPOINT;
      if (!autoHideSidebar) {
        if (nowNarrow && !isNarrow) {
          sidebarOpen = false;
        } else if (!nowNarrow && isNarrow) {
          sidebarOpen = true;
        }
      }
      isNarrow = nowNarrow;
    };
    isNarrow = window.innerWidth < NARROW_BREAKPOINT;
    if (isNarrow && !autoHideSidebar) sidebarOpen = false;
    window.addEventListener("resize", syncViewport);

    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
    systemIsDark = mediaQuery.matches;
    const onSchemeChange = () => {
      systemIsDark = mediaQuery.matches;
      if (theme === "system") {
        void syncWindowAppearance(true);
        if (panes.some((p) => p.document?.hasMermaid)) {
          docRenderKey += 1;
        }
      }
    };
    mediaQuery.addEventListener("change", onSchemeChange);

    const unlisteners: UnlistenFn[] = [];
    let disposed = false;

    void (async () => {
      try {
        const [hasPlans, saved, caps, demo, hist] = await Promise.all([
          invoke<boolean>("has_claude_plans_folder"),
          invoke<AppSettings>("get_settings"),
          invoke<AppearanceCapabilities>("get_appearance_capabilities"),
          invoke<DemoState>("get_demo_state"),
          invoke<HistoryStatus>("get_history_status").catch(() => null),
        ]);
        if (disposed) return;
        hasClaudePlans = hasPlans;
        applySettingsSnapshot(saved);
        blurAvailable = caps.blurAvailable;
        reduceTransparency = caps.reduceTransparency;
        applyCornerRadius(caps.cornerRadius);
        demoState = demo;
        if (hist) historyStatus = hist;
        await syncWindowAppearance();
      } catch {
        // Keep safe defaults if startup metadata load fails.
      }

      try {
        if (!localStorage.getItem(GUIDE_SEEN_KEY)) {
          guideOpen = true;
        }
      } catch {
        // Ignore storage errors.
      }

      await refreshLists();

      // Intercept titlebar double-click before Tauri's default synchronous zoom
      // so macOS animates smoothly from all four sides without jumping top-left.
      // Windows uses native maximize/restore + Win11 Snap Layouts.
      const handleDragRegionDoubleClick = (event: MouseEvent) => {
        if (IS_WINDOWS || event.button !== 0 || event.detail !== 2) return;
        const target = event.target as HTMLElement | null;
        if (!target) return;
        if (target.closest("button, a, input, select, textarea, [role='button'], [role='tab']")) {
          return;
        }
        const dragEl = target.closest<HTMLElement>("[data-tauri-drag-region]");
        if (!dragEl) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        void invoke("toggle_window_zoom").catch(() => {});
      };
      document.addEventListener("mouseup", handleDragRegionDoubleClick, true);
      unlisteners.push(() => {
        document.removeEventListener("mouseup", handleDragRegionDoubleClick, true);
      });

      // Trackpad pinch-to-zoom for document text (macOS WKWebView & Chromium/WebView2).
      // Two-finger pinch emits `wheel` with `ctrlKey: true` (and/or WebKit gesture events).
      let pinchAccum = 0;
      let pinchResetTimer: ReturnType<typeof setTimeout> | null = null;
      let wheelPinchActiveAt = 0;
      let gestureStartSize = fontSize;

      const focusHoveredPaneForPinch = (target: EventTarget | null) => {
        if (sameTextSize || !(target instanceof Element)) return;
        const paneEl = target.closest<HTMLElement>("[data-pane-id]");
        const id = paneEl?.dataset.paneId;
        if (id && id !== focusedPaneId) {
          focusedPaneId = id;
        }
      };

      const isPinchTargetValid = (target: EventTarget | null): boolean => {
        if (!(target instanceof Element)) return false;
        if (settingsOpen || guideOpen || paletteOpen || taskViewOpen || compareOpen) {
          return false;
        }
        return Boolean(target.closest(".col-reader, .document-pane"));
      };

      const handlePinchWheel = (event: WheelEvent) => {
        if (!event.ctrlKey || !isPinchTargetValid(event.target)) return;
        event.preventDefault();
        wheelPinchActiveAt = performance.now();
        focusHoveredPaneForPinch(event.target);

        pinchAccum += -event.deltaY;
        if (pinchResetTimer !== null) clearTimeout(pinchResetTimer);
        pinchResetTimer = setTimeout(() => {
          pinchAccum = 0;
          pinchResetTimer = null;
        }, 160);

        const stepPx = 18;
        if (Math.abs(pinchAccum) >= stepPx) {
          const steps = Math.trunc(pinchAccum / stepPx);
          pinchAccum -= steps * stepPx;
          const base = displayedFontSize;
          setFontSize(base + steps);
        }
      };

      const handleGestureStart = (event: Event) => {
        if (!isPinchTargetValid(event.target)) return;
        event.preventDefault();
        focusHoveredPaneForPinch(event.target);
        gestureStartSize = displayedFontSize;
      };

      const handleGestureChange = (event: Event) => {
        if (!isPinchTargetValid(event.target)) return;
        event.preventDefault();
        if (performance.now() - wheelPinchActiveAt < 250) return;
        const scale = (event as Event & { scale?: number }).scale;
        if (typeof scale === "number" && Number.isFinite(scale) && scale > 0) {
          setFontSize(Math.round(gestureStartSize * scale));
        }
      };

      document.addEventListener("wheel", handlePinchWheel, {
        passive: false,
        capture: true,
      });
      document.addEventListener("gesturestart", handleGestureStart, {
        passive: false,
      });
      document.addEventListener("gesturechange", handleGestureChange, {
        passive: false,
      });
      unlisteners.push(() => {
        if (pinchResetTimer !== null) clearTimeout(pinchResetTimer);
        document.removeEventListener("wheel", handlePinchWheel, true);
        document.removeEventListener("gesturestart", handleGestureStart);
        document.removeEventListener("gesturechange", handleGestureChange);
      });

      const listeners = await Promise.all([
        listen<FileEventPayload>("file-opened", (event) => {
          void openBySessionFileId(event.payload.fileId);
        }),
        listen<string>("open-error", (event) => {
          globalError = event.payload;
        }),
        listen<FileEventPayload>("file-changed", (event) => {
          const match = panes.find(
            (p) => p.sessionFileId === event.payload.fileId && !p.editMode,
          );
          if (match) {
            void reloadPaneDocument(match.paneId, true);
          }
        }),
        listen<IndexedFileChangedPayload>("indexed-file-changed", (event) => {
          handleIndexedFileChanged(event.payload);
        }),
        listen<boolean>("drag-state", (event) => {
          dragActive = event.payload;
        }),
        listen("inbox-updated", () => {
          scheduleRefreshLists();
        }),
        listen<ImportProgressPayload>("folder-import-progress", (event) => {
          importProgress = event.payload;
          if (event.payload.status !== "running") {
            scheduleRefreshLists();
          }
        }),
        listen("open-guide", () => {
          openGuide();
        }),
        listen("close-focused-pane", () => {
          requestCloseFocusedPane();
        }),
        listen<number>("window-corner-radius", (event) => {
          applyCornerRadius(event.payload);
        }),
        listen<{ fileId: number; beside: boolean; review: ActiveReviewInfo | null }>(
          "review-requested",
          async (event) => {
            const { fileId, beside, review } = event.payload;
            await openFileInPane(fileId, beside ? "beside" : "replace");
            if (review) {
              const found = panes.find((p) => p.indexedFileId === fileId);
              if (found) {
                updatePane(found.paneId, { activeReview: review });
              }
            }
            void refreshCliStatus();
          },
        ),
        listen<{ fileId: number }>("review-cleared", (event) => {
          const found = panes.find((p) => p.indexedFileId === event.payload.fileId);
          if (found) {
            updatePane(found.paneId, { activeReview: null, reviewSubmitting: false });
          }
          void refreshCliStatus();
        }),
        listen<{ sessionFileId: number }>("cli-open-session", (event) => {
          void openBySessionFileId(event.payload.sessionFileId);
        }),
      ]);

      if (disposed) {
        for (const unlisten of listeners) unlisten();
        return;
      }
      unlisteners.push(...listeners);

      try {
        const startup = await invoke<PendingStartup>("take_pending_opens");
        if (startup.errors.length > 0) {
          globalError = startup.errors[startup.errors.length - 1];
        }
        if (startup.fileIds.length > 0) {
          await openBySessionFileId(startup.fileIds[startup.fileIds.length - 1]);
        } else if (restoreOpenPanesPref) {
          const savedPanes = await invoke<OpenPanesState>("get_open_panes").catch(
            () => null,
          );
          if (savedPanes && savedPanes.fileIds.length > 0) {
            await restoreOpenPanes(savedPanes);
          } else {
            const last = await invoke<LastFileMeta | null>("get_last_file_meta");
            if (last) {
              await openFileInPane(last.fileId, "replace", {
                projectName: last.projectName,
                relPath: last.relPath,
                fileName: fileNameFromRelPath(last.relPath),
              });
            }
          }
        }
      } catch (err) {
        globalError = String(err);
      }
    })();

    return () => {
      disposed = true;
      autoHideCtrl?.destroy();
      autoHideCtrl = null;
      window.removeEventListener("blur", onWindowBlur);
      document.removeEventListener("mouseleave", onDocumentMouseLeave);
      document.removeEventListener("pointerdown", onDocumentPointerDown, true);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("resize", syncViewport);
      mediaQuery.removeEventListener("change", onSchemeChange);
      if (refreshTimer) clearTimeout(refreshTimer);
      if (settingsSaveTimer) clearTimeout(settingsSaveTimer);
      if (persistPanesTimer) clearTimeout(persistPanesTimer);
      if (copiedTimer) clearTimeout(copiedTimer);
      if (paletteTimer) clearTimeout(paletteTimer);
      for (const t of panePreviewTimers.values()) clearTimeout(t);
      panePreviewTimers.clear();
      for (const unlisten of unlisteners) unlisten();
    };
  });

  function fileNameFromRelPath(relPath: string): string {
    const parts = relPath.split(/[\\/]/).filter(Boolean);
    return parts[parts.length - 1] ?? relPath;
  }

  function applySettingsSnapshot(s: AppSettings): void {
    sidebarWidth = clampSidebarWidth(s.sidebarWidth);
    fontSize = clampFontSize(s.fontSize);
    sameTextSize = s.sameTextSize !== false;
    editorCommand = s.editorCommand;
    autoHideSidebar = s.autoHideSidebar;
    if (!autoHideSidebar) {
      drawerPinned = false;
    }
    sidebarStyle = s.sidebarStyle === "combined" ? "combined" : "classic";
    rowDensity = s.rowDensity === "compact" ? "compact" : "comfortable";
    showPaneNavigator = s.showPaneNavigator !== false;
    sortBy = s.sortBy === "name" ? "name" : "date";
    docFont = s.docFont === "sans" ? "sans" : "serif";
    lineWidth = s.lineWidth === 60 || s.lineWidth === 84 ? s.lineWidth : 72;
    autoHideCtrl?.sync({
      enabled: autoHideSidebar,
      pinned: autoHideSidebar && drawerPinned,
      suspended: isAutoHideSuspended(),
    });
  }

  function currentSettingsPayload(): AppSettings {
    return {
      sidebarWidth: clampSidebarWidth(sidebarWidth),
      fontSize: clampFontSize(fontSize),
      editorCommand,
      autoHideSidebar,
      sidebarStyle,
      rowDensity,
      showPaneNavigator,
      sameTextSize,
      sortBy,
      docFont,
      lineWidth,
    };
  }

  function loadUiPrefs(): void {
    try {
      const raw = localStorage.getItem(UI_PREFS_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw) as Partial<{
        theme: ThemePref;
        surface: SurfaceMode;
        sidebarMaterial: SurfaceMode;
        translucentArea: TranslucentArea;
        blurRadius: number;
        bgOpacity: number;
        listWidth: number;
        drawerWidth: number;
        drawerProjectsHeight: number;
        drawerPinned: boolean;
        vimMode: boolean;
        defaultView: "inbox" | "all";
        restoreOpenPanes: boolean;
        refreshRateCap: RefreshRateCap;
        reduceMotionOverride: "system" | "reduce";
        docLineHeight: number;
        paragraphSpacing: number;
        codeWordWrap: boolean;
        preferredDiffMode: "auto" | "lines" | "split" | "sections";
        editorTabSize: 2 | 4;
        editorWordWrap: boolean;
        showStatsFooter: boolean;
        confirmCloseMultiple: boolean;
        autoOpenOutline: boolean;
        defaultDiffView: boolean;
        expandFrontMatter: boolean;
        editorDefaultPreview: boolean;
        interactiveCheckboxes: boolean;
        showProvenanceBar: boolean;
        autoRealityCheck: boolean;
        realityCheckSymbols: boolean;
        groupStacks: boolean;
      }>;
      if (isThemePref(parsed.theme)) {
        theme = parsed.theme;
      }
      if (typeof parsed.restoreOpenPanes === "boolean") {
        restoreOpenPanesPref = parsed.restoreOpenPanes;
      }
      if (parsed.refreshRateCap === 60 || parsed.refreshRateCap === 120) {
        refreshRateCap = parsed.refreshRateCap;
      }
      setTargetMaxHz(refreshRateCap);
      if (
        parsed.reduceMotionOverride === "system" ||
        parsed.reduceMotionOverride === "reduce"
      ) {
        reduceMotionOverride = parsed.reduceMotionOverride;
      }
      if (typeof document !== "undefined") {
        document.documentElement.dataset.reduceMotion =
          reduceMotionOverride === "reduce" ? "true" : "false";
      }
      if (
        typeof parsed.docLineHeight === "number" &&
        Number.isFinite(parsed.docLineHeight)
      ) {
        docLineHeight = Math.min(2.0, Math.max(1.3, parsed.docLineHeight));
      }
      if (
        typeof parsed.paragraphSpacing === "number" &&
        Number.isFinite(parsed.paragraphSpacing)
      ) {
        paragraphSpacing = Math.min(32, Math.max(6, Math.round(parsed.paragraphSpacing)));
      }
      if (typeof parsed.codeWordWrap === "boolean") {
        codeWordWrap = parsed.codeWordWrap;
      }
      if (
        parsed.preferredDiffMode === "auto" ||
        parsed.preferredDiffMode === "lines" ||
        parsed.preferredDiffMode === "split" ||
        parsed.preferredDiffMode === "sections"
      ) {
        preferredDiffMode = parsed.preferredDiffMode;
      }
      if (parsed.editorTabSize === 2 || parsed.editorTabSize === 4) {
        editorTabSize = parsed.editorTabSize;
      }
      if (typeof parsed.editorWordWrap === "boolean") {
        editorWordWrap = parsed.editorWordWrap;
      }
      if (typeof parsed.vimMode === "boolean") {
        vimMode = parsed.vimMode;
      }
      if (parsed.defaultView === "inbox" || parsed.defaultView === "all") {
        defaultView = parsed.defaultView;
      }
      if (typeof parsed.showStatsFooter === "boolean") {
        showStatsFooter = parsed.showStatsFooter;
      }
      if (typeof parsed.confirmCloseMultiple === "boolean") {
        confirmCloseMultiple = parsed.confirmCloseMultiple;
      }
      if (typeof parsed.autoOpenOutline === "boolean") {
        autoOpenOutline = parsed.autoOpenOutline;
      }
      if (typeof parsed.defaultDiffView === "boolean") {
        defaultDiffView = parsed.defaultDiffView;
      }
      if (typeof parsed.expandFrontMatter === "boolean") {
        expandFrontMatter = parsed.expandFrontMatter;
      }
      if (typeof parsed.editorDefaultPreview === "boolean") {
        editorDefaultPreview = parsed.editorDefaultPreview;
      }
      if (typeof parsed.interactiveCheckboxes === "boolean") {
        interactiveCheckboxes = parsed.interactiveCheckboxes;
      }
      if (typeof parsed.showProvenanceBar === "boolean") {
        showProvenanceBar = parsed.showProvenanceBar;
      }
      if (typeof parsed.autoRealityCheck === "boolean") {
        autoRealityCheck = parsed.autoRealityCheck;
      }
      if (typeof parsed.realityCheckSymbols === "boolean") {
        realityCheckSymbols = parsed.realityCheckSymbols;
      }
      if (typeof parsed.groupStacks === "boolean") {
        groupStacks = parsed.groupStacks;
      }
      const savedSurface = parsed.surface ?? parsed.sidebarMaterial;
      if (savedSurface === "solid" || savedSurface === "translucent") {
        surface = savedSurface;
      }
      if (
        parsed.translucentArea === "full" ||
        parsed.translucentArea === "sidebars" ||
        parsed.translucentArea === "document"
      ) {
        translucentArea = parsed.translucentArea;
      }
      if (typeof parsed.blurRadius === "number") {
        blurRadius = clampBlurRadius(parsed.blurRadius);
      }
      if (typeof parsed.bgOpacity === "number") {
        bgOpacity = clampBgOpacity(parsed.bgOpacity);
      }
      if (typeof parsed.listWidth === "number") {
        listWidth = clampListWidth(parsed.listWidth);
      }
      if (typeof parsed.drawerWidth === "number") {
        drawerWidth = clampDrawerWidth(parsed.drawerWidth);
      }
      if (typeof parsed.drawerProjectsHeight === "number") {
        drawerProjectsHeight = clampDrawerProjectsHeight(
          parsed.drawerProjectsHeight,
        );
      }
      if (typeof parsed.drawerPinned === "boolean") {
        drawerPinned = parsed.drawerPinned;
      }
    } catch {
      // Ignore corrupt local UI prefs.
    }
  }

  function saveUiPrefs(): void {
    try {
      localStorage.setItem(
        UI_PREFS_KEY,
        JSON.stringify({
          theme,
          surface,
          translucentArea,
          blurRadius,
          bgOpacity,
          listWidth,
          drawerWidth,
          drawerProjectsHeight,
          drawerPinned,
          vimMode,
          defaultView,
          restoreOpenPanes: restoreOpenPanesPref,
          refreshRateCap,
          reduceMotionOverride,
          docLineHeight,
          paragraphSpacing,
          codeWordWrap,
          preferredDiffMode,
          editorTabSize,
          editorWordWrap,
          showStatsFooter,
          confirmCloseMultiple,
          autoOpenOutline,
          defaultDiffView,
          expandFrontMatter,
          editorDefaultPreview,
          interactiveCheckboxes,
          showProvenanceBar,
          autoRealityCheck,
          realityCheckSymbols,
          groupStacks,
        }),
      );
    } catch {
      // Ignore quota errors.
    }
  }

  function clampFontSize(size: number): number {
    return Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, size));
  }

  function clampSidebarWidth(width: number): number {
    return Math.min(
      MAX_SIDEBAR_WIDTH,
      Math.max(MIN_SIDEBAR_WIDTH, Math.round(width)),
    );
  }

  function clampListWidth(width: number): number {
    return Math.min(MAX_LIST_WIDTH, Math.max(MIN_LIST_WIDTH, Math.round(width)));
  }

  function clampDrawerWidth(width: number): number {
    return Math.min(
      MAX_DRAWER_WIDTH,
      Math.max(MIN_DRAWER_WIDTH, Math.round(width)),
    );
  }

  function clampDrawerProjectsHeight(height: number): number {
    return Math.min(
      MAX_DRAWER_PROJECTS_HEIGHT,
      Math.max(MIN_DRAWER_PROJECTS_HEIGHT, Math.round(height)),
    );
  }

  function clampBlurRadius(val: number): number {
    return Math.min(MAX_BLUR_RADIUS, Math.max(MIN_BLUR_RADIUS, Math.round(val)));
  }

  function clampBgOpacity(val: number): number {
    return Math.min(MAX_BG_OPACITY, Math.max(MIN_BG_OPACITY, Math.round(val)));
  }

  async function persistCoreSettings(): Promise<void> {
    try {
      const saved = await invoke<AppSettings>("update_settings", {
        settings: currentSettingsPayload(),
      });
      applySettingsSnapshot(saved);
    } catch {
      // Keep UI responsive on background save failures.
    }
  }

  function schedulePersistCoreSettings(): void {
    if (settingsSaveTimer) clearTimeout(settingsSaveTimer);
    settingsSaveTimer = setTimeout(() => {
      settingsSaveTimer = null;
      void persistCoreSettings();
    }, 150);
  }

  function effectivePaneFontSize(pane: DocumentPaneState): number {
    return sameTextSize ? fontSize : clampFontSize(pane.fontSize ?? fontSize);
  }

  function setFontSize(next: number): void {
    const clamped = clampFontSize(next);
    if (sameTextSize || !focusedPane) {
      fontSize = clamped;
      panes = panes.map((p) =>
        p.fontSize !== undefined ? { ...p, fontSize: undefined } : p,
      );
      schedulePersistCoreSettings();
    } else {
      const targetId = focusedPane.paneId;
      updatePane(targetId, { fontSize: clamped });
    }
  }

  function setSameTextSize(next: boolean): void {
    if (next) {
      const target = focusedPane
        ? effectivePaneFontSize(focusedPane)
        : clampFontSize(fontSize);
      fontSize = target;
      panes = panes.map((p) =>
        p.fontSize !== undefined ? { ...p, fontSize: undefined } : p,
      );
      sameTextSize = true;
    } else {
      const seed = clampFontSize(fontSize);
      panes = panes.map((p) =>
        p.fontSize !== undefined ? p : { ...p, fontSize: seed },
      );
      sameTextSize = false;
    }
    schedulePersistCoreSettings();
  }

  function setEditor(next: string): void {
    editorCommand = next;
    void persistCoreSettings();
  }

  function setDocFont(next: DocFont): void {
    docFont = next;
    void persistCoreSettings();
  }

  function setLineWidth(next: LineWidth): void {
    lineWidth = next;
    void persistCoreSettings();
  }

  function setSidebarStyle(next: SidebarStyle): void {
    sidebarStyle = next;
    if (!autoHideSidebar) {
      sidebarOpen = true;
    } else {
      autoHideCtrl?.reconcile();
    }
    void persistCoreSettings();
  }

  function setRowDensity(next: RowDensity): void {
    rowDensity = next;
    void persistCoreSettings();
  }

  function setAutoHideSidebar(next: boolean): void {
    // Keep auto-hide, pin state, focus mode, and docked visibility in one consistent state.
    if (focusMode) focusMode = false;
    resetNativeMenuOpenState();
    autoHideSidebar = next;
    drawerPinned = false;
    sidebarOpen = !next;
    saveUiPrefs();
    autoHideCtrl?.sync({
      enabled: next,
      pinned: false,
      suspended: isAutoHideSuspended(),
    });
    if (next) {
      autoHideCtrl?.hideNow(true);
    }
    void persistCoreSettings();
  }

  function matchesFocusVisible(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    try {
      return target.matches(":focus-visible");
    } catch {
      return false;
    }
  }

  function setDrawerPinned(next: boolean): void {
    const pinned = autoHideSidebar && next;
    if (focusMode && pinned) focusMode = false;
    resetNativeMenuOpenState();
    drawerPinned = pinned;
    saveUiPrefs();
    autoHideCtrl?.sync({
      enabled: autoHideSidebar,
      pinned,
      suspended: isAutoHideSuspended(),
    });
  }

  function setShowPaneNavigator(next: boolean): void {
    showPaneNavigator = next;
    void persistCoreSettings();
  }

  function cancelTaskMorph(): void {
    if (stopTaskMorphLoop) {
      stopTaskMorphLoop();
      stopTaskMorphLoop = null;
    }
    taskMorph = null;
    tiledStripRef?.clearAllFlightStyles();
    taskViewRef?.clearAllFlightStyles();
    if (navWrapEl) {
      navWrapEl.style.opacity = "";
      navWrapEl.style.pointerEvents = "";
    }
    taskViewMorphing = false;
  }

  function applyTaskMorphFrame(morph: ActiveTaskMorph): void {
    const p = Math.max(0, Math.min(1, morph.spring.x));
    const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);

    // Tight symmetric cross-fade so real panes land on their tiles before tiles appear (zero double-text).
    const matchedCardOpacity = clamp01((0.92 - p) / 0.22);
    const matchedTileOpacity = clamp01((p - 0.68) / 0.22);
    const unmatchedCardOpacity = clamp01(1 - p * 2.6);
    const unmatchedTileOpacity = clamp01((p - 0.38) / 0.48);

    for (const pair of morph.pairs) {
      if (pair.matched && pair.cardEl && pair.tileEl) {
        const s = 1 + (pair.targetScale - 1) * p;
        const tx = pair.dx * p;
        const ty = pair.dy * p;
        const clipB = pair.clipBottom * p;
        const localRadius = 8 / Math.max(0.15, s);

        pair.cardEl.style.transformOrigin = "top left";
        pair.cardEl.style.willChange = "transform, opacity";
        pair.cardEl.style.zIndex = "35";
        pair.cardEl.style.transform = `translate3d(${tx.toFixed(2)}px, ${ty.toFixed(2)}px, 0) scale(${s.toFixed(4)})`;
        pair.cardEl.style.clipPath =
          clipB > 0.5
            ? `inset(0 0 ${clipB.toFixed(2)}px 0 round ${localRadius.toFixed(1)}px)`
            : "";
        pair.cardEl.style.opacity = matchedCardOpacity.toFixed(3);

        pair.tileEl.style.willChange = "opacity";
        pair.tileEl.style.transform = "";
        pair.tileEl.style.opacity = matchedTileOpacity.toFixed(3);
      } else {
        if (pair.cardEl) {
          pair.cardEl.style.opacity = unmatchedCardOpacity.toFixed(3);
        }
        if (pair.tileEl) {
          pair.tileEl.style.willChange = "transform, opacity";
          pair.tileEl.style.transform = `translate3d(0, ${((1 - p) * 14).toFixed(2)}px, 0)`;
          pair.tileEl.style.opacity = unmatchedTileOpacity.toFixed(3);
        }
      }
    }

    if (navWrapEl) {
      navWrapEl.style.opacity = clamp01(1 - p * 1.4).toFixed(3);
      navWrapEl.style.pointerEvents = p > 0.15 ? "none" : "";
    }
  }

  function startTaskMorphLoop(): void {
    if (stopTaskMorphLoop) return;
    stopTaskMorphLoop = scheduleSpringTask((dt) => {
      const morph = taskMorph;
      if (!morph) {
        stopTaskMorphLoop = null;
        return false;
      }

      stepSpring(
        morph.spring,
        morph.target,
        SPRING_SHEET.response,
        SPRING_SHEET.bounce,
        dt,
      );

      if (isSpringSettled(morph.spring, morph.target, 0.002, 0.01)) {
        const landedTarget = morph.target;
        stopTaskMorphLoop = null;
        taskMorph = null;
        tiledStripRef?.clearAllFlightStyles();
        taskViewRef?.clearAllFlightStyles();
        if (navWrapEl) {
          navWrapEl.style.opacity = "";
          navWrapEl.style.pointerEvents = "";
        }
        taskViewMorphing = false;
        if (landedTarget === 0) {
          taskViewMounted = false;
        }
        return false;
      }

      applyTaskMorphFrame(morph);
      return true;
    });
  }

  function buildTaskMorphPairs(): TaskMorphPair[] {
    const stageRect = tiledStripRef?.getStageRect() ?? null;
    const minSet = new Set(minimizedPaneIds);
    const pairs: TaskMorphPair[] = [];

    for (const pane of panes) {
      const cardEl = tiledStripRef?.getCardEl(pane.paneId) ?? null;
      const tileEl = taskViewRef?.getTileEl(pane.paneId) ?? null;
      const cardRect = cardEl?.getBoundingClientRect() ?? null;
      const tileRect = tileEl?.getBoundingClientRect() ?? null;
      const isMinimized = minSet.has(pane.paneId);
      const isOnscreen =
        cardRect !== null &&
        cardRect.width > 80 &&
        cardRect.height > 80 &&
        (stageRect === null ||
          (cardRect.right > stageRect.left + 8 &&
            cardRect.left < stageRect.right - 8));

      const matched =
        !isMinimized &&
        isOnscreen &&
        cardEl !== null &&
        tileEl !== null &&
        cardRect !== null &&
        tileRect !== null &&
        tileRect.width > 0 &&
        tileRect.height > 0;

      if (matched) {
        const targetScale = Math.min(1, tileRect.width / cardRect.width);
        const scaledH = cardRect.height * targetScale;
        const clipBottom =
          scaledH > tileRect.height
            ? (scaledH - tileRect.height) / targetScale
            : 0;
        pairs.push({
          paneId: pane.paneId,
          cardEl,
          tileEl,
          matched: true,
          dx: tileRect.left - cardRect.left,
          dy: tileRect.top - cardRect.top,
          targetScale,
          clipBottom,
        });
      } else {
        pairs.push({
          paneId: pane.paneId,
          cardEl,
          tileEl,
          matched: false,
          dx: 0,
          dy: 0,
          targetScale: 1,
          clipBottom: 0,
        });
      }
    }

    return pairs;
  }

  function centerPane(paneId: string, instant = false): void {
    if (!panes.some((p) => p.paneId === paneId)) return;
    tiledStripRef?.centerPane(paneId, instant);
  }

  function setTaskViewOpen(next: boolean, focusPaneId?: string): void {
    if (next && panes.length < 3) return;
    if (next === taskViewOpen && !focusPaneId) return;

    if (next) {
      taskViewReturnPaneId = focusedPaneId;
    }
    const targetPaneId =
      focusPaneId ?? (!next ? taskViewReturnPaneId ?? focusedPaneId ?? undefined : undefined);

    if (targetPaneId && panes.some((p) => p.paneId === targetPaneId)) {
      if (minimizedPaneIds.includes(targetPaneId)) {
        minimizedPaneIds = minimizedPaneIds.filter((id) => id !== targetPaneId);
      }
      if (maximizedPaneId !== null && maximizedPaneId !== targetPaneId) {
        maximizedPaneId = null;
      }
      focusedPaneId = targetPaneId;
      schedulePersistOpenPanes();
    }

    if (prefersReducedMotion()) {
      cancelTaskMorph();
      taskViewOpen = next;
      taskViewMounted = next;
      if (!next && targetPaneId) {
        void tick().then(() => centerPane(targetPaneId, true));
      }
      return;
    }

    // Clicking mid-flight reverses the exact live spring & velocity with zero jump.
    if (taskMorph && taskViewMounted) {
      taskViewOpen = next;
      taskMorph.target = next ? 1 : 0;
      taskViewRef?.setFlightInteractive(next);
      startTaskMorphLoop();
      return;
    }

    if (next) {
      flushSync(() => {
        taskViewOpen = true;
        taskViewMounted = true;
        taskViewMorphing = true;
      });
      tiledStripRef?.clearAllFlightStyles();
      taskViewRef?.clearAllFlightStyles();
      const pairs = buildTaskMorphPairs();
      tiledStripRef?.setFlightMode(true);
      taskViewRef?.setFlightInteractive(true);
      taskMorph = { spring: { x: 0, v: 0 }, target: 1, pairs };
      applyTaskMorphFrame(taskMorph);
      startTaskMorphLoop();
      return;
    }

    // Closing Task View: clear flight overflow first so centerPane sets real scrollLeft while still covered.
    tiledStripRef?.clearAllFlightStyles();
    taskViewRef?.clearAllFlightStyles();
    if (targetPaneId) {
      centerPane(targetPaneId, true);
    }
    flushSync(() => {
      taskViewOpen = false;
      taskViewMorphing = true;
    });
    if (targetPaneId) {
      centerPane(targetPaneId, true);
    }
    const pairs = buildTaskMorphPairs();
    tiledStripRef?.setFlightMode(true);
    taskViewRef?.setFlightInteractive(false);
    taskMorph = { spring: { x: 1, v: 0 }, target: 0, pairs };
    applyTaskMorphFrame(taskMorph);
    startTaskMorphLoop();
  }

  function jumpToPane(paneId: string): void {
    if (!panes.some((p) => p.paneId === paneId)) return;
    if (taskViewOpen) {
      setTaskViewOpen(false, paneId);
      return;
    }
    if (minimizedPaneIds.includes(paneId)) {
      minimizedPaneIds = minimizedPaneIds.filter((id) => id !== paneId);
    }
    if (maximizedPaneId !== null && maximizedPaneId !== paneId) {
      maximizedPaneId = null;
    }
    focusedPaneId = paneId;
    schedulePersistOpenPanes();
    void tick().then(() => centerPane(paneId));
  }

  async function setSortBy(next: SortMode): Promise<void> {
    sortBy = next;
    await persistCoreSettings();
    await refreshLists();
  }

  function setTheme(next: ThemePref): void {
    theme = next;
    saveUiPrefs();
    void syncWindowAppearance(true);
    if (panes.some((p) => p.document?.hasMermaid)) {
      docRenderKey += 1;
    }
  }

  function setVimMode(next: boolean): void {
    vimMode = next;
    saveUiPrefs();
  }

  function setDefaultView(next: "inbox" | "all"): void {
    defaultView = next;
    saveUiPrefs();
  }

  function setShowStatsFooter(next: boolean): void {
    showStatsFooter = next;
    saveUiPrefs();
  }

  function setConfirmCloseMultiple(next: boolean): void {
    confirmCloseMultiple = next;
    saveUiPrefs();
  }

  function setAutoOpenOutline(next: boolean): void {
    autoOpenOutline = next;
    saveUiPrefs();
  }

  function setDefaultDiffView(next: boolean): void {
    defaultDiffView = next;
    saveUiPrefs();
  }

  function setExpandFrontMatter(next: boolean): void {
    expandFrontMatter = next;
    saveUiPrefs();
  }

  function setEditorDefaultPreview(next: boolean): void {
    editorDefaultPreview = next;
    panes = panes.map((p) => (p.editMode ? p : { ...p, editorShowPreview: next }));
    saveUiPrefs();
  }

  function setInteractiveCheckboxes(next: boolean): void {
    interactiveCheckboxes = next;
    saveUiPrefs();
  }

  function setShowProvenanceBar(next: boolean): void {
    showProvenanceBar = next;
    saveUiPrefs();
  }

  function setAutoRealityCheck(next: boolean): void {
    autoRealityCheck = next;
    saveUiPrefs();
  }

  function setRealityCheckSymbols(next: boolean): void {
    realityCheckSymbols = next;
    saveUiPrefs();
  }

  function setGroupStacks(next: boolean): void {
    groupStacks = next;
    saveUiPrefs();
  }

  async function toggleFilePinned(fileIds: number[]): Promise<void> {
    if (fileIds.length === 0) return;
    const rows = fileIds.map((id) => findFileRow(id)).filter((r): r is FileRow => r !== null);
    const allPinned = rows.length > 0 && rows.every((r) => Boolean(r.pinned));
    try {
      await Promise.all(
        fileIds.map((id) => invoke("set_file_pinned", { fileId: id, pinned: !allPinned })),
      );
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function toggleFileArchived(fileIds: number[]): Promise<void> {
    if (fileIds.length === 0) return;
    const rows = fileIds.map((id) => findFileRow(id)).filter((r): r is FileRow => r !== null);
    const allArchived = rows.length > 0 && rows.every((r) => Boolean(r.archived));
    try {
      await Promise.all(
        fileIds.map((id) => invoke("set_file_archived", { fileId: id, archived: !allArchived })),
      );
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function setFileTriageOverride(
    fileId: number,
    level: "decision" | "fyi" | null,
  ): Promise<void> {
    try {
      await invoke("set_file_triage_override", { fileId, level });
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function cycleFileTriage(fileId: number): Promise<void> {
    const row = findFileRow(fileId);
    if (!row) return;
    const current =
      row.triageOverride && row.triageOverride !== "none"
        ? row.triageOverride
        : row.triageLevel;
    const next = current === "decision" ? "fyi" : "decision";
    await setFileTriageOverride(fileId, next);
  }

  async function openTagsModal(fileId: number): Promise<void> {
    const row = findFileRow(fileId);
    const fileName = row
      ? formatDisplayFileName(row.fileName, row.relPath, row.projectName)
      : "document.md";
    try {
      allTags = await invoke<string[]>("list_all_tags");
    } catch {
      allTags = [];
    }
    tagsModalFile = {
      fileId,
      fileName,
      tags: row?.tags ? [...row.tags] : [],
    };
  }

  async function saveTagsForModal(nextTags: string[]): Promise<void> {
    const target = tagsModalFile;
    if (!target) return;
    tagsModalFile = null;
    try {
      await invoke<string[]>("set_file_tags", {
        fileId: target.fileId,
        tags: nextTags,
      });
      allTags = await invoke<string[]>("list_all_tags").catch(() => allTags);
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function runRealityCheckForPane(
    paneId: string,
    forceRefresh = false,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    const fid = pane.indexedFileId;
    updatePane(paneId, { realityLoading: true });
    try {
      const report = await invoke<RealityReport>("check_file_reality", {
        fileId: fid,
        includeSymbols: realityCheckSymbols,
        forceRefresh,
      });
      const current = panes.find((p) => p.paneId === paneId);
      if (current && current.indexedFileId === fid) {
        updatePane(paneId, { realityReport: report, realityLoading: false });
      }
    } catch (err) {
      const current = panes.find((p) => p.paneId === paneId);
      if (current && current.indexedFileId === fid) {
        updatePane(paneId, { realityLoading: false });
        if (!String(err).includes("Superseded")) {
          paneNotice = String(err);
        }
      }
    }
  }

  function handleToggleReality(paneId: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    const next = !pane.showReality;
    updatePane(paneId, { showReality: next });
    if (next && !pane.realityReport && !pane.realityLoading) {
      void runRealityCheckForPane(paneId, false);
    }
  }

  async function handleJumpToSourceLine(paneId: string, line: number): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    if (pane.editMode) {
      updatePane(paneId, { pendingJumpLine: line });
      return;
    }
    updatePane(paneId, { pendingJumpLine: line });
    await togglePaneEdit(paneId);
  }

  async function refreshCliStatus(): Promise<void> {
    try {
      cliStatus = await invoke<CliStatusInfo>("get_cli_status");
    } catch {
      cliStatus = null;
    }
  }

  async function handleInstallCli(): Promise<void> {
    cliBusy = true;
    cliNotice = null;
    try {
      const installed = await invoke<string>("install_cli_symlink");
      cliNotice = `Installed symlink at ${installed}. Add ~/.local/bin to your PATH if needed.`;
      await refreshCliStatus();
    } catch (err) {
      cliNotice = String(err);
    } finally {
      cliBusy = false;
    }
  }

  async function handleSetDiffViewMode(
    paneId: string,
    mode: "lines" | "split" | "sections",
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    updatePane(paneId, { diffViewMode: mode });
    if (
      mode === "sections" &&
      pane.indexedFileId !== null &&
      !pane.sectionDiff &&
      !pane.sectionDiffLoading
    ) {
      updatePane(paneId, { sectionDiffLoading: true });
      try {
        const report = await invoke<SectionDiffReport | null>("get_section_diff", {
          fileId: pane.indexedFileId,
          includeLineDiffs: true,
        });
        updatePane(paneId, { sectionDiff: report, sectionDiffLoading: false });
      } catch {
        updatePane(paneId, { sectionDiffLoading: false });
      }
    }
  }

  async function handleRevertDiffHunk(
    paneId: string,
    hunkIndex: number,
    confirmNoBackup: boolean,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    if (!pane.diskHash) {
      await reloadPaneDocument(paneId, true);
      updatePane(paneId, { errorMsg: "File changed on disk. Reloaded without reverting." });
      return;
    }
    updatePane(paneId, { revertingHunk: true });
    try {
      const resp = await invoke<RevertHunkResponse>("revert_diff_hunk", {
        fileId: pane.indexedFileId,
        hunkIndex,
        expectedHash: pane.diskHash,
        confirmNoBackup,
      });
      if (resp.status === "conflict") {
        await reloadPaneDocument(paneId, true);
        updatePane(paneId, { errorMsg: "File changed on disk before revert. Reloaded." });
      } else if (resp.status === "needsConfirmNoBackup") {
        updatePane(paneId, { errorMsg: "History is off — confirm revert without backup first." });
      } else {
        updatePane(paneId, { diskHash: resp.newHash, sectionDiff: null });
        await reloadPaneDocument(paneId, true);
        paneNotice = "Reverted change hunk.";
      }
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    } finally {
      updatePane(paneId, { revertingHunk: false });
    }
  }

  async function handleSubmitReviewDecision(
    paneId: string,
    decision: "approved" | "changes_requested" | "dismissed",
    note: string | null,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    updatePane(paneId, { reviewSubmitting: true });
    try {
      await invoke("submit_review_decision", {
        fileId: pane.indexedFileId,
        decision,
        note,
      });
      updatePane(paneId, { activeReview: null, reviewSubmitting: false });
      paneNotice =
        decision === "approved"
          ? "Review approved."
          : decision === "changes_requested"
            ? "Sent feedback back to agent."
            : "Review dismissed.";
      void refreshCliStatus();
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err), reviewSubmitting: false });
    }
  }

  function toggleSidebarOrDrawer(): void {
    // Single authoritative toggle for all buttons, shortcuts, and menu states.
    if (focusMode) {
      focusMode = false;
    }
    resetNativeMenuOpenState();
    if (autoHideSidebar) {
      if (drawerPinned) {
        drawerPinned = false;
        saveUiPrefs();
        autoHideCtrl?.sync({
          enabled: true,
          pinned: false,
          suspended: false,
        });
        autoHideCtrl?.hideNow(true);
      } else if (drawerOverlayShown) {
        autoHideCtrl?.hideNow(false);
      } else if (autoHideCtrl) {
        autoHideCtrl.sync({
          enabled: true,
          pinned: false,
          suspended: false,
        });
        autoHideCtrl.forceOpen();
      } else {
        drawerState = "open";
      }
    } else {
      sidebarOpen = !sidebarOpen;
    }
  }

  function resetLayoutWidths(): void {
    sidebarWidth = DEFAULT_SIDEBAR_WIDTH;
    listWidth = DEFAULT_LIST_WIDTH;
    drawerWidth = DEFAULT_DRAWER_WIDTH;
    drawerProjectsHeight = DEFAULT_DRAWER_PROJECTS_HEIGHT;
    try {
      localStorage.removeItem("document-pane-widths-v1");
    } catch {
      // Ignore storage errors.
    }
    tiledStripRef?.reloadWidthPrefs();
    saveUiPrefs();
    void persistCoreSettings();
  }

  function resetAllUiPrefs(): void {
    theme = "system";
    surface = "solid";
    translucentArea = "sidebars";
    blurRadius = DEFAULT_BLUR_RADIUS;
    bgOpacity = DEFAULT_BG_OPACITY;
    vimMode = false;
    defaultView = "inbox";
    restoreOpenPanesPref = true;
    refreshRateCap = 60;
    setTargetMaxHz(60);
    reduceMotionOverride = "system";
    if (typeof document !== "undefined") {
      document.documentElement.dataset.reduceMotion = "false";
    }
    docLineHeight = 1.6;
    paragraphSpacing = 16;
    codeWordWrap = true;
    preferredDiffMode = "auto";
    editorTabSize = 2;
    editorWordWrap = true;
    showStatsFooter = true;
    confirmCloseMultiple = true;
    autoOpenOutline = false;
    defaultDiffView = true;
    expandFrontMatter = false;
    editorDefaultPreview = true;
    interactiveCheckboxes = true;
    showProvenanceBar = true;
    autoRealityCheck = true;
    realityCheckSymbols = false;
    groupStacks = true;
    drawerPinned = false;
    saveUiPrefs();
    void syncWindowAppearance(true);
    if (panes.some((p) => p.document?.hasMermaid)) {
      docRenderKey += 1;
    }
  }

  let lastCornerRadius = -1;
  function applyCornerRadius(radius: number): void {
    if (typeof document === "undefined") return;
    const safe = Number.isFinite(radius) ? Math.max(0, Math.round(radius)) : 0;
    if (safe === lastCornerRadius) return;
    lastCornerRadius = safe;
    document.documentElement.style.setProperty(
      "--window-corner-radius",
      `${safe}px`,
    );
  }

  async function syncWindowAppearance(forceReclip = false): Promise<void> {
    try {
      const caps = await invoke<AppearanceCapabilities>("set_window_appearance", {
        translucent: surface === "translucent",
        blurRadius: clampBlurRadius(blurRadius),
        forceReclip,
      });
      blurAvailable = caps.blurAvailable;
      reduceTransparency = caps.reduceTransparency;
      applyCornerRadius(caps.cornerRadius);
    } catch {
      // Keep CSS appearance responsive outside native macOS runtime.
    }
  }

  function setSurface(next: SurfaceMode): void {
    surface = next;
    saveUiPrefs();
    void syncWindowAppearance();
  }

  function setTranslucentArea(next: TranslucentArea): void {
    translucentArea = next;
    saveUiPrefs();
  }

  function setBlurRadius(next: number): void {
    blurRadius = clampBlurRadius(next);
    saveUiPrefs();
    void syncWindowAppearance();
  }

  function setBgOpacity(next: number): void {
    bgOpacity = clampBgOpacity(next);
    saveUiPrefs();
  }

  function resetAppearance(): void {
    theme = "system";
    surface = "solid";
    translucentArea = "sidebars";
    blurRadius = DEFAULT_BLUR_RADIUS;
    bgOpacity = DEFAULT_BG_OPACITY;
    saveUiPrefs();
    void syncWindowAppearance();
    if (panes.some((p) => p.document?.hasMermaid)) {
      docRenderKey += 1;
    }
  }

  function createEmptyPane(overrides: Partial<DocumentPaneState> = {}): DocumentPaneState {
    paneCounter += 1;
    return {
      paneId: `pane-${paneCounter}`,
      indexedFileId: null,
      sessionFileId: null,
      projectName: "",
      relPath: "",
      fileName: "Untitled",
      document: null,
      diff: null,
      showDiff: false,
      activeHunk: 0,
      expandedDiffRuns: [],
      comments: [],
      showComments: false,
      commentDraft: null,
      selectedDiffRange: null,
      scrollTop: 0,
      navHistory: [],
      navIndex: -1,
      fileMissing: false,
      errorMsg: null,
      loading: false,
      editMode: false,
      editorSource: null,
      editorCurrentText: "",
      editorDirty: false,
      editorSaving: false,
      editorConflict: null,
      editorSaveError: null,
      editorNotice: null,
      editorShowPreview: editorDefaultPreview,
      editorPreviewDoc: null,
      editorSavedSinceOpen: false,
      visibleMarkedRead: false,
      ...overrides,
    };
  }

  function updatePane(
    paneId: string,
    patch:
      | Partial<DocumentPaneState>
      | ((prev: DocumentPaneState) => DocumentPaneState),
  ): void {
    panes = panes.map((p) =>
      p.paneId === paneId ? (typeof patch === "function" ? patch(p) : { ...p, ...patch }) : p,
    );
  }

  function currentOpenPanesPayload(): OpenPanesState {
    const fileIds = panes
      .map((p) => p.indexedFileId)
      .filter((id): id is number => id !== null)
      .slice(0, MAX_OPEN_PANES);
    const focused =
      panes.find((p) => p.paneId === focusedPaneId)?.indexedFileId ??
      fileIds[0] ??
      null;
    const minFileIds = minimizedPaneIds
      .map((pid) => panes.find((p) => p.paneId === pid)?.indexedFileId ?? null)
      .filter((id): id is number => id !== null);
    return {
      fileIds,
      focusedFileId: focused,
      minimizedFileIds: minFileIds,
    };
  }

  async function flushPersistOpenPanes(): Promise<void> {
    if (persistPanesTimer) {
      clearTimeout(persistPanesTimer);
      persistPanesTimer = null;
    }
    try {
      await invoke("save_open_panes", { panes: currentOpenPanesPayload() });
    } catch {
      // Non-fatal background state persistence.
    }
  }

  function schedulePersistOpenPanes(): void {
    if (persistPanesTimer) clearTimeout(persistPanesTimer);
    persistPanesTimer = setTimeout(() => {
      persistPanesTimer = null;
      void flushPersistOpenPanes();
    }, 150);
  }

  function focusExistingPane(pane: DocumentPaneState): void {
    focusedPaneId = pane.paneId;
    if (minimizedPaneIds.includes(pane.paneId)) {
      minimizedPaneIds = minimizedPaneIds.filter((id) => id !== pane.paneId);
    }
    if (maximizedPaneId !== null && maximizedPaneId !== pane.paneId) {
      maximizedPaneId = null;
    }
    schedulePersistOpenPanes();
    void tick().then(() => centerPane(pane.paneId));
  }

  function findFileRow(fileId: number): FileRow | null {
    return (
      visibleFiles.find((f) => f.id === fileId) ??
      inboxFiles.find((f) => f.id === fileId) ??
      allFiles.find((f) => f.id === fileId) ??
      projectFiles.find((f) => f.id === fileId) ??
      null
    );
  }

  async function loadIndexedIntoPane(
    paneId: string,
    fileId: number,
    fallbackMeta?: { projectName: string; relPath: string; fileName: string },
    pushHistory = true,
    forceDiff = false,
  ): Promise<void> {
    const seq = (paneOpenSeq.get(paneId) ?? 0) + 1;
    paneOpenSeq.set(paneId, seq);
    const row = findFileRow(fileId);

    updatePane(paneId, (prev) => {
      const nextHistory = pushHistory
        ? [...prev.navHistory.slice(0, prev.navIndex + 1), fileId]
        : prev.navHistory.length > 0
          ? prev.navHistory
          : [fileId];
      const nextIdx = pushHistory
        ? nextHistory.length - 1
        : Math.max(0, Math.min(prev.navIndex, nextHistory.length - 1));
      return {
        ...prev,
        indexedFileId: fileId,
        projectName: row?.projectName ?? fallbackMeta?.projectName ?? prev.projectName,
        relPath: row?.relPath ?? fallbackMeta?.relPath ?? prev.relPath,
        fileName: row?.fileName ?? fallbackMeta?.fileName ?? prev.fileName,
        loading: true,
        errorMsg: null,
        editMode: false,
        editorSource: null,
        editorCurrentText: "",
        editorDirty: false,
        editorSaving: false,
        editorConflict: null,
        editorSaveError: null,
        editorNotice: null,
        editorPreviewDoc: null,
        editorSavedSinceOpen: false,
        commentDraft: null,
        selectedDiffRange: null,
        scrollTop: 0,
        visibleMarkedRead: false,
        navHistory: nextHistory,
        navIndex: nextIdx,
      };
    });

    try {
      const result = await invoke<IndexedOpenResult>("open_indexed_file", {
        fileId,
        markRead: false,
      });
      if (paneOpenSeq.get(paneId) !== seq) return;
      const showDiff =
        forceDiff
          ? !!(result.diff && result.diff.hunkCount > 0)
          : defaultDiffView && !!(result.diff && result.diff.hunkCount > 0);
      const nextComments = await invoke<CommentRow[]>("list_comments", {
        fileId: result.indexedFileId,
      }).catch(() => []);
      if (paneOpenSeq.get(paneId) !== seq) return;

      updatePane(paneId, {
        indexedFileId: result.indexedFileId,
        sessionFileId: result.document.fileId,
        fileName: result.document.fileName,
        document: result.document,
        diff: result.diff,
        showDiff,
        showOutline: autoOpenOutline && result.document.headings.length > 0,
        activeHunk: 0,
        expandedDiffRuns: [],
        comments: nextComments,
        showComments: nextComments.some((c) => c.status !== "resolved"),
        fileMissing: false,
        loading: false,
        diskHash: result.diskHash ?? null,
        provenance: result.provenance ?? [],
        realityReport: null,
        realityLoading: false,
        showReality: false,
      });
      schedulePersistOpenPanes();
      if (autoRealityCheck) {
        void runRealityCheckForPane(paneId, false);
      }
    } catch (err) {
      if (paneOpenSeq.get(paneId) === seq) {
        updatePane(paneId, {
          loading: false,
          errorMsg: String(err),
        });
      }
    }
  }

  async function restoreOpenPanes(saved: OpenPanesState): Promise<void> {
    const ids = Array.from(new Set(saved.fileIds)).slice(0, MAX_OPEN_PANES);
    const created: DocumentPaneState[] = [];
    for (const fid of ids) {
      const row = findFileRow(fid);
      created.push(
        createEmptyPane({
          indexedFileId: fid,
          projectName: row?.projectName ?? "",
          relPath: row?.relPath ?? "",
          fileName: row?.fileName ?? "Loading…",
          navHistory: [fid],
          navIndex: 0,
        }),
      );
    }
    panes = created;
    const minSet = new Set(saved.minimizedFileIds);
    minimizedPaneIds = created
      .filter((p) => p.indexedFileId !== null && minSet.has(p.indexedFileId))
      .map((p) => p.paneId);
    const focusMatch = created.find(
      (p) => p.indexedFileId === saved.focusedFileId,
    );
    focusedPaneId = focusMatch?.paneId ?? created[0]?.paneId ?? null;
    await Promise.all(
      created.map((p) =>
        p.indexedFileId !== null
          ? loadIndexedIntoPane(p.paneId, p.indexedFileId, undefined, false)
          : Promise.resolve(),
      ),
    );
  }

  function promptDiscard(
    title: string,
    message: string,
    confirmLabel: string,
    onConfirm: () => void,
  ): void {
    pendingDiscard = { title, message, confirmLabel, onConfirm };
    void tick().then(() => discardCancelBtnEl?.focus());
  }

  async function openFileInPane(
    fileId: number,
    mode: "replace" | "beside" | "split",
    fallbackMeta?: { projectName: string; relPath: string; fileName: string },
    forceDiff = false,
  ): Promise<void> {
    paneNotice = null;
    const existing = panes.find((p) => p.indexedFileId === fileId);
    if (existing) {
      focusExistingPane(existing);
      if (forceDiff && existing.diff && existing.diff.hunkCount > 0) {
        updatePane(existing.paneId, { showDiff: true });
      }
      return;
    }

    if (mode === "replace" && focusedPane) {
      const target = focusedPane;
      if (target.editorDirty) {
        promptDiscard(
          "Unsaved changes",
          `Your edits to ${target.fileName} have not been saved yet.`,
          "Discard",
          () => {
            void loadIndexedIntoPane(target.paneId, fileId, fallbackMeta, true, forceDiff);
          },
        );
        return;
      }
      if (minimizedPaneIds.includes(target.paneId)) {
        minimizedPaneIds = minimizedPaneIds.filter((id) => id !== target.paneId);
      }
      await loadIndexedIntoPane(target.paneId, fileId, fallbackMeta, true, forceDiff);
      return;
    }

    if (panes.length >= MAX_OPEN_PANES) {
      paneNotice = `Maximum ${MAX_OPEN_PANES} panes open. Close a pane to open another.`;
      return;
    }

    const row = findFileRow(fileId);
    const created = createEmptyPane({
      indexedFileId: fileId,
      projectName: row?.projectName ?? fallbackMeta?.projectName ?? "",
      relPath: row?.relPath ?? fallbackMeta?.relPath ?? "",
      fileName: row?.fileName ?? fallbackMeta?.fileName ?? "Loading…",
      navHistory: [fileId],
      navIndex: 0,
    });
    if (focusedPaneId !== null) {
      const idx = panes.findIndex((p) => p.paneId === focusedPaneId);
      const next = [...panes];
      next.splice(idx >= 0 ? idx + 1 : next.length, 0, created);
      panes = next;
    } else {
      panes = [...panes, created];
    }
    if (maximizedPaneId !== null) maximizedPaneId = null;
    focusedPaneId = created.paneId;
    void tick().then(() => centerPane(created.paneId));
    await loadIndexedIntoPane(created.paneId, fileId, fallbackMeta, false, forceDiff);
  }

  async function openMultipleInSplit(fileIds: number[]): Promise<void> {
    paneNotice = null;
    const unique = Array.from(new Set(fileIds));
    if (unique.length === 0) return;

    let truncated = false;
    let firstFocus: string | null = null;
    const toOpen: number[] = [];

    for (const fid of unique) {
      const existing = panes.find((p) => p.indexedFileId === fid);
      if (existing) {
        if (!firstFocus) firstFocus = existing.paneId;
        if (minimizedPaneIds.includes(existing.paneId)) {
          minimizedPaneIds = minimizedPaneIds.filter((id) => id !== existing.paneId);
        }
        continue;
      }
      if (panes.length + toOpen.length >= MAX_OPEN_PANES) {
        truncated = true;
        break;
      }
      toOpen.push(fid);
    }

    const newPanes: DocumentPaneState[] = [];
    for (const fid of toOpen) {
      const row = findFileRow(fid);
      const p = createEmptyPane({
        indexedFileId: fid,
        projectName: row?.projectName ?? "",
        relPath: row?.relPath ?? "",
        fileName: row?.fileName ?? "Loading…",
        navHistory: [fid],
        navIndex: 0,
      });
      newPanes.push(p);
      if (!firstFocus) firstFocus = p.paneId;
    }

    if (newPanes.length > 0) {
      panes = [...panes, ...newPanes];
      if (maximizedPaneId !== null) maximizedPaneId = null;
    }
    if (firstFocus) {
      focusedPaneId = firstFocus;
    }
    if (truncated) {
      paneNotice = `Opened up to ${MAX_OPEN_PANES} panes (the maximum). Close a pane to open more.`;
    }
    await Promise.all(
      newPanes.map((p) =>
        p.indexedFileId !== null
          ? loadIndexedIntoPane(p.paneId, p.indexedFileId, undefined, false)
          : Promise.resolve(),
      ),
    );
    schedulePersistOpenPanes();
  }

  async function openBySessionFileId(fileId: number): Promise<void> {
    try {
      const next = await invoke<RenderedDocument>("get_document", { fileId });
      await openStandaloneDoc(next);
    } catch (err) {
      globalError = String(err);
    }
  }

  async function openStandaloneDoc(next: RenderedDocument): Promise<void> {
    const apply = () => {
      if (focusedPane) {
        updatePane(focusedPane.paneId, {
          indexedFileId: null,
          sessionFileId: next.fileId,
          projectName: "",
          relPath: "",
          fileName: next.fileName,
          document: next,
          diff: null,
          showDiff: false,
          activeHunk: 0,
          expandedDiffRuns: [],
          comments: [],
          showComments: false,
          commentDraft: null,
          fileMissing: false,
          errorMsg: null,
          loading: false,
          editMode: false,
          editorSource: null,
          editorCurrentText: "",
          editorDirty: false,
          editorConflict: null,
          editorSaveError: null,
          editorNotice: null,
          editorPreviewDoc: null,
          navHistory: [],
          navIndex: -1,
          visibleMarkedRead: true,
        });
      } else {
        const created = createEmptyPane({
          sessionFileId: next.fileId,
          fileName: next.fileName,
          document: next,
          visibleMarkedRead: true,
        });
        panes = [created];
        focusedPaneId = created.paneId;
      }
      schedulePersistOpenPanes();
    };

    if (focusedPane?.editorDirty) {
      promptDiscard(
        "Unsaved changes",
        `Your edits to ${focusedPane.fileName} have not been saved yet.`,
        "Discard",
        apply,
      );
      return;
    }
    apply();
  }

  async function openFile(): Promise<void> {
    try {
      const picked = await invoke<RenderedDocument | null>(
        "pick_and_open_markdown",
      );
      if (picked) {
        await openStandaloneDoc(picked);
      }
    } catch (err) {
      globalError = String(err);
    }
  }

  function closePaneNow(paneId: string): void {
    const timer = panePreviewTimers.get(paneId);
    if (timer) {
      clearTimeout(timer);
      panePreviewTimers.delete(paneId);
    }
    const idx = panes.findIndex((p) => p.paneId === paneId);
    if (idx === -1) return;
    const nextPanes = panes.filter((p) => p.paneId !== paneId);
    panes = nextPanes;
    minimizedPaneIds = minimizedPaneIds.filter((id) => id !== paneId);
    if (maximizedPaneId === paneId) maximizedPaneId = null;
    if (focusedPaneId === paneId) {
      const fallback = nextPanes[Math.min(idx, nextPanes.length - 1)] ?? null;
      focusedPaneId = fallback?.paneId ?? null;
    }
    void flushPersistOpenPanes();
  }

  function requestClosePane(paneId: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    if (pane.editorDirty) {
      promptDiscard(
        "Unsaved changes",
        `Your edits to ${pane.fileName} have not been saved yet.`,
        "Discard and close",
        () => closePaneNow(paneId),
      );
      return;
    }
    closePaneNow(paneId);
  }

  function requestCloseFocusedPane(): void {
    if (compareOpen) {
      closeCompareView();
      return;
    }
    if (focusedPaneId) {
      requestClosePane(focusedPaneId);
    }
  }

  let closeAllModalOpen = $state(false);
  let closeAllBusy = $state(false);
  let closeAllUndo = $state<{
    panes: DocumentPaneState[];
    focusedPaneId: string | null;
    minimizedPaneIds: string[];
    maximizedPaneId: string | null;
    widthsRaw: string | null;
    sameWidth: boolean;
    count: number;
  } | null>(null);
  let closeAllUndoTimer: ReturnType<typeof setTimeout> | null = null;
  let dirtyPanesForCloseAll = $derived(panes.filter((p) => p.editorDirty));

  function executeCloseAll(): void {
    if (panes.length === 0) return;
    cancelTaskMorph();
    if (closeAllUndoTimer !== null) {
      clearTimeout(closeAllUndoTimer);
      closeAllUndoTimer = null;
    }
    let widthsRaw: string | null = null;
    try {
      widthsRaw = localStorage.getItem("document-pane-widths-v1");
    } catch {
      widthsRaw = null;
    }
    const snapshot = {
      panes: [...panes],
      focusedPaneId,
      minimizedPaneIds: [...minimizedPaneIds],
      maximizedPaneId,
      widthsRaw,
      sameWidth: panesSameWidth,
      count: panes.length,
    };
    for (const p of panes) {
      const timer = panePreviewTimers.get(p.paneId);
      if (timer) {
        clearTimeout(timer);
        panePreviewTimers.delete(p.paneId);
      }
    }
    panes = [];
    focusedPaneId = null;
    minimizedPaneIds = [];
    maximizedPaneId = null;
    taskViewOpen = false;
    taskViewMounted = false;
    closeAllModalOpen = false;
    closeAllUndo = snapshot;
    closeAllUndoTimer = setTimeout(() => {
      closeAllUndoTimer = null;
      closeAllUndo = null;
    }, 10_000);
    void flushPersistOpenPanes();
  }

  function requestCloseAllPanes(): void {
    if (panes.length === 0) return;
    if (panes.some((p) => p.editorDirty)) {
      closeAllModalOpen = true;
      return;
    }
    if (confirmCloseMultiple && panes.length >= 2) {
      closeAllModalOpen = true;
      return;
    }
    executeCloseAll();
  }

  async function saveAllAndClosePanes(): Promise<void> {
    if (closeAllBusy) return;
    closeAllBusy = true;
    try {
      const dirty = panes.filter((p) => p.editorDirty);
      for (const p of dirty) {
        if (!p.editorSource || p.indexedFileId === null) continue;
        await handlePaneSave(p.paneId, p.editorCurrentText, p.editorSource.hash);
      }
      if (!panes.some((p) => p.editorDirty)) {
        executeCloseAll();
      } else {
        closeAllModalOpen = false;
        paneNotice = "Some files still have unsaved changes or conflicts.";
      }
    } finally {
      closeAllBusy = false;
    }
  }

  function undoCloseAll(): void {
    const snap = closeAllUndo;
    if (!snap) return;
    if (closeAllUndoTimer !== null) {
      clearTimeout(closeAllUndoTimer);
      closeAllUndoTimer = null;
    }
    closeAllUndo = null;
    if (snap.widthsRaw !== null) {
      try {
        localStorage.setItem("document-pane-widths-v1", snap.widthsRaw);
      } catch {
        // Ignore quota errors.
      }
    }
    panesSameWidth = snap.sameWidth;
    panes = snap.panes;
    focusedPaneId = snap.focusedPaneId;
    minimizedPaneIds = snap.minimizedPaneIds;
    maximizedPaneId = snap.maximizedPaneId;
    void tick().then(() => {
      tiledStripRef?.reloadWidthPrefs();
    });
    void flushPersistOpenPanes();
  }

  function requestCloseOtherPanes(keepPaneId: string): void {
    const others = panes.filter((p) => p.paneId !== keepPaneId);
    if (others.length === 0) return;
    const dirtyOthers = others.filter((p) => p.editorDirty);
    const execute = () => {
      for (const p of others) {
        const timer = panePreviewTimers.get(p.paneId);
        if (timer) {
          clearTimeout(timer);
          panePreviewTimers.delete(p.paneId);
        }
      }
      panes = panes.filter((p) => p.paneId === keepPaneId);
      minimizedPaneIds = minimizedPaneIds.filter((id) => id === keepPaneId);
      if (maximizedPaneId !== keepPaneId) maximizedPaneId = null;
      focusedPaneId = keepPaneId;
      void flushPersistOpenPanes();
    };
    if (dirtyOthers.length > 0) {
      promptDiscard(
        "Unsaved changes",
        `${dirtyOthers.length} other ${dirtyOthers.length === 1 ? "pane has" : "panes have"} unsaved edits.`,
        "Discard and close others",
        execute,
      );
      return;
    }
    execute();
  }

  function togglePaneMinimize(paneId: string): void {
    if (minimizedPaneIds.includes(paneId)) {
      minimizedPaneIds = minimizedPaneIds.filter((id) => id !== paneId);
      focusedPaneId = paneId;
    } else {
      if (maximizedPaneId === paneId) maximizedPaneId = null;
      minimizedPaneIds = [...minimizedPaneIds, paneId];
      if (focusedPaneId === paneId) {
        const next = panes.find(
          (p) => p.paneId !== paneId && !minimizedPaneIds.includes(p.paneId),
        );
        if (next) focusedPaneId = next.paneId;
      }
    }
    schedulePersistOpenPanes();
    autoHideCtrl?.reconcile();
  }

  function togglePaneMaximize(paneId: string): void {
    if (maximizedPaneId === paneId) {
      maximizedPaneId = null;
      autoHideCtrl?.reconcile();
      return;
    }
    minimizedPaneIds = minimizedPaneIds.filter((id) => id !== paneId);
    maximizedPaneId = paneId;
    focusedPaneId = paneId;
    autoHideCtrl?.reconcile();
  }

  function handleReorderPanes(ids: string[]): void {
    const byId = new Map(panes.map((p) => [p.paneId, p]));
    const reordered: DocumentPaneState[] = [];
    for (const id of ids) {
      const p = byId.get(id);
      if (p) {
        reordered.push(p);
        byId.delete(id);
      }
    }
    for (const p of byId.values()) reordered.push(p);
    panes = reordered;
    schedulePersistOpenPanes();
  }

  function handlePaneBack(paneId: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.navIndex <= 0) return;
    const targetIdx = pane.navIndex - 1;
    const targetId = pane.navHistory[targetIdx];
    const go = () => {
      updatePane(paneId, { navIndex: targetIdx });
      void loadIndexedIntoPane(paneId, targetId, undefined, false);
    };
    if (pane.editorDirty) {
      promptDiscard(
        "Unsaved changes",
        `Your edits to ${pane.fileName} have not been saved yet.`,
        "Discard",
        go,
      );
      return;
    }
    go();
  }

  function handlePaneForward(paneId: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.navIndex >= pane.navHistory.length - 1) return;
    const targetIdx = pane.navIndex + 1;
    const targetId = pane.navHistory[targetIdx];
    const go = () => {
      updatePane(paneId, { navIndex: targetIdx });
      void loadIndexedIntoPane(paneId, targetId, undefined, false);
    };
    if (pane.editorDirty) {
      promptDiscard(
        "Unsaved changes",
        `Your edits to ${pane.fileName} have not been saved yet.`,
        "Discard",
        go,
      );
      return;
    }
    go();
  }

  async function handlePaneBecameVisible(indexedFileId: number): Promise<void> {
    const matching = panes.filter((p) => p.indexedFileId === indexedFileId);
    if (matching.length === 0 || matching.every((p) => p.visibleMarkedRead)) {
      return;
    }
    for (const p of matching) {
      updatePane(p.paneId, { visibleMarkedRead: true });
    }
    try {
      await invoke("mark_pane_visible_read", { fileId: indexedFileId });
      await refreshLists();
    } catch {
      // Leave unread state retryable if IPC fails.
    }
  }

  function handleIndexedFileChanged(payload: IndexedFileChangedPayload): void {
    for (const pane of panes) {
      if (pane.indexedFileId !== payload.fileId) continue;
      if (payload.missing) {
        // Keep unsaved editor drafts completely intact!
        updatePane(pane.paneId, { fileMissing: true });
      } else if (!pane.editMode) {
        void reloadPaneDocument(pane.paneId, true);
      } else {
        updatePane(pane.paneId, { fileMissing: false });
      }
    }
  }

  async function reloadPaneDocument(
    paneId: string,
    preserveScroll: boolean,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.sessionFileId === null) return;
    try {
      if (pane.indexedFileId !== null) {
        const result = await invoke<IndexedReloadResult>(
          "reload_indexed_document",
          {
            fileId: pane.sessionFileId,
            indexedFileId: pane.indexedFileId,
          },
        );
        if (result.status === "missing") {
          updatePane(paneId, { fileMissing: true });
        } else if (result.status === "updated" && result.document) {
          const nextComments = await invoke<CommentRow[]>("list_comments", {
            fileId: pane.indexedFileId,
          }).catch(() => pane.comments);
          updatePane(paneId, (prev) => ({
            ...prev,
            document: result.document,
            diff: result.diff,
            fileName: result.document?.fileName ?? prev.fileName,
            expandedDiffRuns: [],
            showDiff: !!(result.diff && result.diff.hunkCount > 0 && prev.showDiff),
            comments: nextComments,
            fileMissing: false,
            diskHash: result.diskHash ?? prev.diskHash ?? null,
            scrollTop: preserveScroll ? prev.scrollTop : 0,
          }));
        } else if (result.status === "unchanged" && pane.fileMissing) {
          updatePane(paneId, { fileMissing: false });
        }
        return;
      }

      const result = await invoke<ReloadResult>("reload_document", {
        fileId: pane.sessionFileId,
      });
      if (result.status === "missing") {
        updatePane(paneId, { fileMissing: true });
      } else if (result.status === "updated") {
        updatePane(paneId, {
          document: result.document,
          fileMissing: false,
          scrollTop: preserveScroll ? pane.scrollTop : 0,
        });
      }
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  // Per-pane editing
  async function togglePaneEdit(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    if (pane.editMode) {
      if (pane.editorDirty) {
        promptDiscard(
          "Unsaved changes",
          `Your edits to ${pane.fileName} have not been saved yet.`,
          "Discard",
          () => closePaneEditNow(paneId),
        );
        return;
      }
      closePaneEditNow(paneId);
      return;
    }

    try {
      const [src] = await Promise.all([
        invoke<EditableSource>("get_file_source", { fileId: pane.indexedFileId }),
        refreshHistoryStatus(),
      ]);
      updatePane(paneId, {
        editMode: true,
        editorSource: src,
        editorCurrentText: src.content,
        editorDirty: false,
        editorSaving: false,
        editorConflict: null,
        editorSaveError: null,
        editorNotice: null,
        editorSavedSinceOpen: false,
      });
      if (pane.editorShowPreview) {
        await runPanePreviewRender(paneId, src.content);
      }
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  function closePaneEditNow(paneId: string): void {
    const t = panePreviewTimers.get(paneId);
    if (t) {
      clearTimeout(t);
      panePreviewTimers.delete(paneId);
    }
    updatePane(paneId, {
      editMode: false,
      editorSource: null,
      editorCurrentText: "",
      editorDirty: false,
      editorSaving: false,
      editorConflict: null,
      editorSaveError: null,
      editorNotice: null,
      editorPreviewDoc: null,
      editorSavedSinceOpen: false,
    });
    docRenderKey += 1;
  }

  function schedulePanePreview(paneId: string, content: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane?.editorShowPreview) return;
    const prev = panePreviewTimers.get(paneId);
    if (prev) clearTimeout(prev);
    panePreviewTimers.set(
      paneId,
      setTimeout(() => {
        panePreviewTimers.delete(paneId);
        void runPanePreviewRender(paneId, content);
      }, 150),
    );
  }

  async function runPanePreviewRender(
    paneId: string,
    content: string,
  ): Promise<void> {
    const seq = (panePreviewSeq.get(paneId) ?? 0) + 1;
    panePreviewSeq.set(paneId, seq);
    try {
      const rendered = await invoke<RenderedDocument>("render_preview_markdown", {
        content,
      });
      if (panePreviewSeq.get(paneId) !== seq) return;
      updatePane(paneId, { editorPreviewDoc: rendered });
    } catch {
      // Keep prior preview visible on transient errors.
    }
  }

  async function handlePaneSave(
    paneId: string,
    content: string,
    expectedHash: string,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || !pane.editorSource || pane.indexedFileId === null || pane.editorSaving) {
      return;
    }
    const src = pane.editorSource;
    const fileId = pane.indexedFileId;
    updatePane(paneId, {
      editorSaving: true,
      editorSaveError: null,
      editorNotice: null,
    });
    try {
      const resp = await invoke<SaveFileResponse>("save_file", {
        fileId,
        content,
        expectedHash,
        lineEnding: src.lineEnding,
        trailingNewline: src.trailingNewline,
      });
      if (resp.status === "conflict") {
        updatePane(paneId, {
          editorSaving: false,
          editorConflict: {
            diskHash: resp.diskHash,
            diskContent: resp.diskContent,
          },
        });
        return;
      }
      updatePane(paneId, {
        diskHash: resp.newHash,
        editorSaving: false,
        editorConflict: null,
        editorSource: {
          ...src,
          content,
          hash: resp.newHash,
          byteLen: resp.byteLen,
        },
        editorCurrentText: content,
        editorDirty: false,
        editorSavedSinceOpen: true,
        editorNotice: resp.backupStored
          ? null
          : "Saved without a backup copy because version history is off or unavailable.",
      });
      await reloadPaneDocument(paneId, true);
      await Promise.all([refreshLists(), refreshHistoryStatus()]);
    } catch (err) {
      updatePane(paneId, {
        editorSaving: false,
        editorSaveError: String(err),
      });
    }
  }

  async function handlePaneTakeTheirs(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    updatePane(paneId, {
      editorSaveError: null,
      editorConflict: null,
      editorNotice: null,
    });
    try {
      const src = await invoke<EditableSource>("get_file_source", {
        fileId: pane.indexedFileId,
      });
      updatePane(paneId, {
        editorSource: src,
        editorCurrentText: src.content,
        editorDirty: false,
      });
      if (pane.editorShowPreview) {
        await runPanePreviewRender(paneId, src.content);
      }
    } catch (err) {
      updatePane(paneId, { editorSaveError: String(err) });
    }
  }

  function handlePaneTogglePreview(paneId: string): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    const next = !pane.editorShowPreview;
    updatePane(paneId, { editorShowPreview: next });
    if (next && pane.editorSource) {
      void runPanePreviewRender(paneId, pane.editorCurrentText || pane.editorSource.content);
    }
  }

  // Enhancements (local images, syntax highlight, Mermaid) per pane
  async function enhanceRenderedArticle(
    container: HTMLElement,
    pane: DocumentPaneState,
  ): Promise<void> {
    const currentDoc = pane.document;
    if (!currentDoc || currentDoc.mode !== "markdown") return;
    const token = (paneRenderTokens.get(pane.paneId) ?? 0) + 1;
    paneRenderTokens.set(pane.paneId, token);
    const isStale = () => paneRenderTokens.get(pane.paneId) !== token;

    const tasks: Promise<void>[] = [];
    if (currentDoc.localImages.length > 0) {
      tasks.push(hydrateLocalImages(container, currentDoc.fileId, isStale));
    }
    if (currentDoc.hasCodeBlocks) {
      tasks.push(
        import("$lib/highlight")
          .then(({ highlightCodeBlocks }) => {
            if (!isStale()) highlightCodeBlocks(container);
          })
          .catch(() => {}),
      );
    }
    if (currentDoc.hasMermaid) {
      tasks.push(
        import("$lib/mermaid")
          .then(({ renderMermaidBlocks }) =>
            !isStale() ? renderMermaidBlocks(container, isStale, theme) : undefined,
          )
          .catch(() => {}),
      );
    }
    if (currentDoc.hasMath) {
      tasks.push(
        import("$lib/math")
          .then(({ renderMathElements }) => {
            if (!isStale()) renderMathElements(container, isStale);
          })
          .catch(() => {}),
      );
    }
    await Promise.all(tasks);
  }

  async function hydrateLocalImages(
    container: HTMLElement,
    fileId: number,
    isStale: () => boolean,
  ): Promise<void> {
    const slots = container.querySelectorAll<HTMLElement>(
      "span.local-image-slot[data-local-image]",
    );
    let totalDecodedBytes = 0;
    for (const slot of slots) {
      if (isStale()) return;
      const rawId = slot.dataset.localImage;
      if (!rawId) continue;
      const imageId = Number.parseInt(rawId, 10);
      if (!Number.isInteger(imageId) || imageId < 0) continue;
      const alt = slot.textContent ?? "";
      if (totalDecodedBytes >= MAX_TOTAL_IMAGE_BYTES) {
        slot.className = "local-image-missing";
        slot.textContent = alt
          ? `[image skipped (document limit): ${alt}]`
          : "[image skipped (document limit)]";
        continue;
      }
      try {
        const dataUri = await invoke<string>("read_local_image", {
          fileId,
          imageId,
        });
        if (isStale()) return;
        if (!SAFE_DATA_URI.test(dataUri)) continue;
        totalDecodedBytes += Math.floor((dataUri.length * 3) / 4);
        if (totalDecodedBytes > MAX_TOTAL_IMAGE_BYTES) continue;
        const img = document.createElement("img");
        img.className = "doc-image";
        img.src = dataUri;
        img.alt = alt;
        img.loading = "lazy";
        slot.replaceWith(img);
      } catch {
        if (isStale()) return;
        slot.className = "local-image-missing";
        slot.textContent = alt
          ? `[image unavailable: ${alt}]`
          : "[image unavailable]";
      }
    }
  }

  // Diff & Comments per pane
  async function handlePaneToggleDiff(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    let diff = pane.diff;
    if (!diff && pane.indexedFileId !== null) {
      diff = await invoke<DocumentDiff | null>("get_indexed_diff", {
        fileId: pane.indexedFileId,
      }).catch(() => null);
      updatePane(paneId, { diff });
    }
    if (!diff || diff.hunkCount === 0) return;
    updatePane(paneId, { showDiff: !pane.showDiff, activeHunk: 0 });
  }

  function handlePaneJumpHunk(paneId: string, delta: 1 | -1): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane?.diff || pane.diff.hunkCount === 0) return;
    const count = pane.diff.hunkCount;
    const nextHunk = !pane.showDiff
      ? delta === 1
        ? 0
        : count - 1
      : (pane.activeHunk + delta + count) % count;
    updatePane(paneId, { showDiff: true, activeHunk: nextHunk });
  }

  function handlePaneExpandDiffRun(paneId: string, runId: number): void {
    updatePane(paneId, (prev) =>
      prev.expandedDiffRuns.includes(runId)
        ? prev
        : { ...prev, expandedDiffRuns: [...prev.expandedDiffRuns, runId] },
    );
  }

  function handlePaneDiffLineClick(
    paneId: string,
    idx: number,
    event: MouseEvent,
  ): void {
    updatePane(paneId, (prev) => {
      const cur = prev.selectedDiffRange;
      if (event.shiftKey && cur !== null) {
        return {
          ...prev,
          selectedDiffRange: {
            startIdx: Math.min(cur.startIdx, idx),
            endIdx: Math.max(cur.startIdx, idx),
          },
        };
      }
      if (cur && cur.startIdx === idx && cur.endIdx === idx) {
        return { ...prev, selectedDiffRange: null };
      }
      return { ...prev, selectedDiffRange: { startIdx: idx, endIdx: idx } };
    });
  }

  async function handlePaneMarkReviewed(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    try {
      await invoke("mark_reviewed", { fileId: pane.indexedFileId });
      updatePane(paneId, {
        diff: null,
        showDiff: false,
        activeHunk: 0,
        expandedDiffRuns: [],
      });
      await refreshLists();
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function handlePaneSubmitComment(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null || !pane.commentDraft) return;
    const body = pane.commentDraft.body.trim();
    if (!body) return;
    try {
      await invoke("add_comment", {
        fileId: pane.indexedFileId,
        quote: pane.commentDraft.quote,
        lineStart: pane.commentDraft.lineStart,
        lineEnd: pane.commentDraft.lineEnd,
        body,
      });
      const rows = await invoke<CommentRow[]>("list_comments", {
        fileId: pane.indexedFileId,
      });
      updatePane(paneId, {
        comments: rows,
        commentDraft: null,
        showComments: true,
      });
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function handlePaneToggleCommentResolved(
    paneId: string,
    comment: CommentRow,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    const nextStatus = comment.status === "resolved" ? "open" : "resolved";
    try {
      await invoke("set_comment_status", {
        commentId: comment.id,
        status: nextStatus,
      });
      const rows = await invoke<CommentRow[]>("list_comments", {
        fileId: pane.indexedFileId,
      });
      updatePane(paneId, { comments: rows });
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function handlePaneDeleteComment(
    paneId: string,
    commentId: number,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    try {
      await invoke("delete_comment", { commentId });
      const rows = await invoke<CommentRow[]>("list_comments", {
        fileId: pane.indexedFileId,
      });
      updatePane(paneId, { comments: rows });
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function handlePaneCopyComments(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    try {
      await invoke("copy_comments_for_agent", { fileId: pane.indexedFileId });
      copiedFeedback = true;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copiedFeedback = false;
        copiedTimer = null;
      }, 1500);
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  // History & Compare view
  async function refreshHistoryStatus(): Promise<void> {
    try {
      historyStatus = await invoke<HistoryStatus>("get_history_status");
    } catch {
      // Keep prior status.
    }
  }

  async function toggleHistoryEnabled(enabled: boolean): Promise<void> {
    if (historyBusy) return;
    historyBusy = true;
    try {
      historyStatus = await invoke<HistoryStatus>("set_history_enabled", {
        enabled,
      });
      if (compareOpen && compareFileId !== null) {
        await refreshCompareHistory(compareFileId, compareSelectedIds);
      }
    } catch (err) {
      globalError = String(err);
    } finally {
      historyBusy = false;
    }
  }

  async function openDeleteAllHistoryConfirm(): Promise<void> {
    confirmDeleteAllHistory = true;
    await tick();
    deleteAllCancelBtnEl?.focus();
  }

  async function confirmAndDeleteAllHistory(): Promise<void> {
    if (historyBusy) return;
    historyBusy = true;
    confirmDeleteAllHistory = false;
    try {
      historyStatus = await invoke<HistoryStatus>("delete_all_history");
      if (compareOpen && compareFileId !== null) {
        await refreshCompareHistory(compareFileId, []);
      }
    } catch (err) {
      globalError = String(err);
    } finally {
      historyBusy = false;
    }
  }

  function defaultCompareSelection(hist: FileHistoryPayload): number[] {
    const sorted = [...hist.versions].sort(
      (a, b) =>
        a.versionNumber - b.versionNumber ||
        a.createdAt - b.createdAt ||
        a.id - b.id,
    );
    if (sorted.length >= 2) {
      return [sorted[sorted.length - 2].id, sorted[sorted.length - 1].id];
    }
    if (sorted.length === 1) return [sorted[0].id];
    return [];
  }

  async function openCompareViewForPane(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) {
      globalError =
        "Version history is available for indexed project files. Add this folder first.";
      return;
    }
    await openCompareView(pane.indexedFileId, pane.fileName);
  }

  async function openCompareView(
    fileId: number,
    fileName?: string,
    preferredVersionIds?: number[],
  ): Promise<void> {
    settingsOpen = false;
    paletteOpen = false;
    compareFileId = fileId;
    compareFileName = fileName ?? findFileRow(fileId)?.fileName ?? "document.md";
    compareBanner = null;
    compareRestoredSinceOpen = false;
    autoHideCtrl?.reset();
    compareOpen = true;
    await refreshCompareHistory(fileId, preferredVersionIds);
  }

  function openVersionCompareFromTimeline(
    fileId: number,
    prevVersionId: number | null,
    versionId: number,
  ): void {
    const ids = prevVersionId !== null ? [prevVersionId, versionId] : [versionId];
    void openCompareView(fileId, findFileRow(fileId)?.fileName, ids);
  }

  async function markTimelineFileReviewed(fileId: number): Promise<void> {
    try {
      await invoke("mark_reviewed", { fileId });
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function refreshCompareHistory(
    fileId: number,
    preferredIds?: number[],
  ): Promise<void> {
    const seq = ++compareSeq;
    compareLoading = true;
    try {
      const hist = await invoke<FileHistoryPayload>("list_file_versions", {
        fileId,
      });
      if (seq !== compareSeq || compareFileId !== fileId) return;
      compareHistory = hist;
      const validIds = new Set(hist.versions.map((v) => v.id));
      let nextIds =
        preferredIds !== undefined
          ? preferredIds.filter((id) => validIds.has(id))
          : defaultCompareSelection(hist);
      if (
        preferredIds === undefined ||
        (nextIds.length === 0 && preferredIds.length > 0)
      ) {
        nextIds = defaultCompareSelection(hist);
      }
      compareSelectedIds = nextIds;
      if (nextIds.length === 0) {
        comparePayload = null;
        return;
      }
      const payload = await invoke<ComparePayload>("get_compare_cards", {
        fileId,
        versionIds: nextIds,
        chunkOffset: 0,
        chunkLimit: COMPARE_CHUNK_LIMIT,
      });
      if (seq !== compareSeq || compareFileId !== fileId) return;
      comparePayload = payload;
    } catch (err) {
      if (seq === compareSeq) compareBanner = String(err);
    } finally {
      if (seq === compareSeq) compareLoading = false;
    }
  }

  async function selectCompareVersions(versionIds: number[]): Promise<void> {
    if (compareFileId === null) return;
    const fileId = compareFileId;
    const seq = ++compareSeq;
    compareSelectedIds = versionIds;
    compareBanner = null;
    if (versionIds.length === 0) {
      comparePayload = null;
      return;
    }
    compareLoading = true;
    try {
      const payload = await invoke<ComparePayload>("get_compare_cards", {
        fileId,
        versionIds,
        chunkOffset: 0,
        chunkLimit: COMPARE_CHUNK_LIMIT,
      });
      if (seq !== compareSeq || compareFileId !== fileId) return;
      comparePayload = payload;
    } catch (err) {
      if (seq === compareSeq) compareBanner = String(err);
    } finally {
      if (seq === compareSeq) compareLoading = false;
    }
  }

  async function loadMoreCompareRows(
    versionId: number,
    nextOffset: number,
  ): Promise<void> {
    if (
      compareFileId === null ||
      !comparePayload ||
      compareSelectedIds.length === 0
    ) {
      return;
    }
    const fileId = compareFileId;
    const activeSelection = [...compareSelectedIds];
    try {
      const chunk = await invoke<ComparePayload>("get_compare_cards", {
        fileId,
        versionIds: activeSelection,
        chunkOffset: nextOffset,
        chunkLimit: COMPARE_CHUNK_LIMIT,
      });
      if (compareFileId !== fileId || !comparePayload) return;
      const fetchedCard = chunk.cards.find((c) => c.version.id === versionId);
      if (!fetchedCard) return;
      comparePayload = {
        ...comparePayload,
        cards: comparePayload.cards.map((card) =>
          card.version.id === versionId
            ? {
                ...card,
                loadedOffset: 0,
                rows: [...card.rows, ...fetchedCard.rows],
                hasMore: fetchedCard.hasMore,
              }
            : card,
        ),
      };
    } catch (err) {
      compareBanner = String(err);
    }
  }

  async function handleCompareRestore(
    versionId: number,
    expectedHash: string | null,
    confirmRecreate = false,
  ): Promise<void> {
    if (compareFileId === null) return;
    const fileId = compareFileId;
    compareBanner = null;
    try {
      const res = await invoke<RestoreResult>("restore_version", {
        fileId,
        versionId,
        expectedHash,
        confirmRecreate,
      });
      if (res.status === "needsConfirmRecreate") {
        pendingRecreateRestore = { versionId, expectedHash };
        await tick();
        recreateCancelBtnEl?.focus();
        return;
      }
      if (res.status === "conflict") {
        compareBanner =
          "The file changed on disk before Restore finished. Refreshed history — review the latest version and try again.";
        await refreshCompareHistory(fileId, compareSelectedIds);
        return;
      }
      compareRestoredSinceOpen = true;
      compareBanner = res.backupStored
        ? "Restored selected version."
        : "Restored without a backup copy because version history is off or unavailable.";
      await Promise.all([
        refreshCompareHistory(fileId, compareSelectedIds),
        refreshLists(),
        refreshHistoryStatus(),
      ]);
      for (const p of panes) {
        if (p.indexedFileId !== fileId) continue;
        if (!p.editMode) {
          await reloadPaneDocument(p.paneId, true);
        } else if (!p.editorDirty) {
          await handlePaneTakeTheirs(p.paneId);
        }
      }
    } catch (err) {
      compareBanner = String(err);
    }
  }

  async function handleDeleteFileHistory(): Promise<void> {
    if (compareFileId === null) return;
    const fileId = compareFileId;
    compareBanner = null;
    try {
      historyStatus = await invoke<HistoryStatus>("delete_file_history", {
        fileId,
      });
      comparePayload = null;
      compareSelectedIds = [];
      await refreshCompareHistory(fileId, []);
    } catch (err) {
      compareBanner = String(err);
    }
  }

  function closeCompareView(): void {
    compareOpen = false;
    pendingRecreateRestore = null;
    compareBanner = null;
    autoHideCtrl?.reset();
    if (compareRestoredSinceOpen) {
      compareRestoredSinceOpen = false;
      docRenderKey += 1;
    }
  }

  // Folders / Lists / Guide / Demo
  function scheduleRefreshLists(): void {
    if (refreshTimer) clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => {
      refreshTimer = null;
      void refreshLists();
    }, 120);
  }

  async function refreshLists(): Promise<void> {
    const seq = ++listSeq;
    const targetMode = viewMode;
    try {
      const [nextProjects, nextInbox, nextAll, nextTimeline] = await Promise.all([
        invoke<ProjectSummary[]>("list_projects"),
        invoke<FileRow[]>("list_inbox"),
        invoke<FileRow[]>("list_all_files"),
        invoke<TimelineEntry[]>("list_changes_timeline").catch(() => []),
      ]);
      if (seq !== listSeq) return;
      projects = nextProjects;
      inboxFiles = nextInbox;
      allFiles = nextAll;
      timelineEntries = Array.isArray(nextTimeline) ? nextTimeline : [];

      if (typeof targetMode === "number") {
        if (!nextProjects.some((p) => p.id === targetMode)) {
          viewMode = "inbox";
          projectFiles = [];
        } else {
          const nextProj = await invoke<FileRow[]>("list_project_files", {
            projectId: targetMode,
          });
          if (seq !== listSeq) return;
          projectFiles = nextProj;
        }
      }

      if (selectedIndex >= visibleFiles.length) {
        selectedIndex = Math.max(0, visibleFiles.length - 1);
      }
    } catch (err) {
      if (seq === listSeq) globalError = String(err);
    }
  }

  async function switchView(next: ViewMode): Promise<void> {
    viewMode = next;
    selectedIndex = 0;
    selectedFileIds = [];
    selectionAnchorIndex = null;
    const seq = ++listSeq;
    try {
      if (next === "all") {
        const nextAll = await invoke<FileRow[]>("list_all_files");
        if (seq === listSeq) allFiles = nextAll;
      } else if (typeof next === "number") {
        const nextProj = await invoke<FileRow[]>("list_project_files", {
          projectId: next,
        });
        if (seq === listSeq) projectFiles = nextProj;
      }
    } catch (err) {
      if (seq === listSeq) globalError = String(err);
    }
  }

  async function addFolder(): Promise<void> {
    globalError = null;
    try {
      await invoke<boolean>("add_project_folders");
    } catch (err) {
      globalError = String(err);
    }
  }

  async function importProjectsFromFolder(): Promise<void> {
    if (importDiscovering) return;
    globalError = null;
    importDiscovering = true;
    try {
      const discovery = await invoke<DiscoverProjectsResponse | null>(
        "pick_import_parent",
      );
      if (discovery) {
        importDiscovery = discovery;
      }
    } catch (err) {
      globalError = String(err);
    } finally {
      importDiscovering = false;
    }
  }

  async function confirmImportDiscovery(
    batchId: number,
    candidateIds: number[],
  ): Promise<void> {
    if (importConfirmBusy) return;
    globalError = null;
    importConfirmBusy = true;
    try {
      await invoke<number>("start_folder_import", {
        batchId,
        candidateIds,
      });
      importDiscovery = null;
    } catch (err) {
      globalError = String(err);
      importDiscovery = null;
    } finally {
      importConfirmBusy = false;
    }
  }

  function cancelImportDiscovery(): void {
    importDiscovery = null;
    void invoke("cancel_import_discovery").catch(() => {});
  }

  function cancelFolderImport(): void {
    void invoke("cancel_folder_import").catch(() => {});
  }

  async function retryFailedImports(): Promise<void> {
    globalError = null;
    try {
      await invoke<number>("retry_failed_imports");
    } catch (err) {
      globalError = String(err);
    }
  }

  async function addClaudePlans(): Promise<void> {
    globalError = null;
    try {
      await invoke<ProjectSummary>("add_claude_plans_folder");
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function toggleMute(project: ProjectSummary): Promise<void> {
    try {
      await invoke("toggle_project_muted", {
        projectId: project.id,
        muted: !project.muted,
      });
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function removeProject(project: ProjectSummary): Promise<void> {
    try {
      await invoke("remove_project", { projectId: project.id });
      if (viewMode === project.id) {
        viewMode = "inbox";
        projectFiles = [];
      }
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function markAllRead(): Promise<void> {
    try {
      await invoke("mark_all_read", {
        projectId: typeof viewMode === "number" ? viewMode : null,
      });
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function markFileReadState(
    fileIds: number[],
    read: boolean,
  ): Promise<void> {
    try {
      await Promise.all(
        fileIds.map((fileId) =>
          invoke(read ? "mark_read" : "mark_unread", { fileId }),
        ),
      );
      await refreshLists();
    } catch (err) {
      globalError = String(err);
    }
  }

  async function openExternalForPane(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    try {
      await invoke("open_in_editor", {
        indexedFileId: pane.indexedFileId,
        sessionFileId: pane.indexedFileId === null ? pane.sessionFileId : null,
      });
    } catch (err) {
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function revealInFinder(
    opts: { fileId?: number; projectId?: number },
  ): Promise<void> {
    try {
      await invoke("reveal_in_finder", opts);
    } catch (err) {
      globalError = String(err);
    }
  }

  async function copyFilePath(fileId: number): Promise<void> {
    try {
      await invoke("copy_path", { fileId });
    } catch (err) {
      globalError = String(err);
    }
  }

  function openGuide(): void {
    paletteOpen = false;
    settingsOpen = false;
    guideOpen = true;
  }

  function closeGuide(): void {
    guideOpen = false;
    try {
      localStorage.setItem(GUIDE_SEEN_KEY, "1");
    } catch {
      // Ignore storage errors.
    }
  }

  function openSettingsModal(): void {
    paletteOpen = false;
    settingsOpen = true;
    confirmDeleteAllHistory = false;
    void refreshHistoryStatus();
    void refreshCliStatus();
  }

  async function runTryDemo(): Promise<void> {
    if (demoBusy) return;
    demoBusy = true;
    globalError = null;
    try {
      const next = await invoke<DemoState>("try_demo");
      demoState = next;
      await refreshLists();
      if (next.fileId !== null) {
        await openFileInPane(
          next.fileId,
          "replace",
          {
            projectName: "sample-demo",
            relPath: "plan.md",
            fileName: "plan.md",
          },
          next.edited,
        );
      }
    } catch (err) {
      globalError = String(err);
    } finally {
      demoBusy = false;
    }
  }

  async function runRemoveDemo(): Promise<void> {
    if (demoBusy) return;
    const oldFid = demoState.fileId;
    const dirtyPane = oldFid !== null
      ? panes.find((p) => p.indexedFileId === oldFid && p.editorDirty)
      : undefined;
    const execute = async () => {
      demoBusy = true;
      globalError = null;
      try {
        const oldPid = demoState.projectId;
        if (oldFid !== null) {
          for (const p of panes.filter((x) => x.indexedFileId === oldFid)) {
            closePaneNow(p.paneId);
          }
        }
        await invoke("remove_demo");
        demoState = { exists: false, edited: false, projectId: null, fileId: null };
        if (oldPid !== null && viewMode === oldPid) {
          viewMode = "inbox";
          projectFiles = [];
        }
        await refreshLists();
      } catch (err) {
        globalError = String(err);
      } finally {
        demoBusy = false;
      }
    };
    if (dirtyPane) {
      promptDiscard(
        "Unsaved changes",
        "Your edits to the demo file have not been saved yet.",
        "Discard and remove demo",
        () => {
          void execute();
        },
      );
      return;
    }
    await execute();
  }

  // External links
  async function handleDocumentClick(event: MouseEvent): Promise<void> {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest("a");
    if (!anchor) return;
    event.preventDefault();
    const href = anchor.getAttribute("href")?.trim() ?? "";
    if (!href || !ALLOWED_LINK_SCHEME.test(href)) {
      globalError =
        "Link blocked. Only http, https, and mailto links can open outside the app.";
      return;
    }
    try {
      const info = await invoke<ExternalUrlInfo>("prepare_external_link", {
        url: href,
      });
      lastFocusedLink = anchor;
      linkError = null;
      pendingUrl = info.url;
      pendingUrlHost = info.host;
      pendingUrlHasUserinfo = info.hasUserinfo;
      await tick();
      cancelBtnEl?.focus();
    } catch (err) {
      globalError = String(err);
    }
  }

  function closeLinkModal(): void {
    pendingUrl = null;
    pendingUrlHost = null;
    pendingUrlHasUserinfo = false;
    linkError = null;
    lastFocusedLink?.focus();
    lastFocusedLink = null;
  }

  async function confirmOpenLink(): Promise<void> {
    if (!pendingUrl) return;
    try {
      await invoke("open_external_url", { url: pendingUrl });
      closeLinkModal();
    } catch (err) {
      linkError = String(err);
    }
  }

  // Native Tauri right-click context menus
  function handleSidebarContextMenu(event: MouseEvent): void {
    if ((event.target as HTMLElement | null)?.closest(".project-row-wrap")) {
      return;
    }
    void showSidebarMenu(event, {
      sidebarStyle,
      autoHideSidebar,
      drawerPinned,
      onSelectSidebarStyle: (style) => setSidebarStyle(style),
      onToggleAutoHide: (next) => setAutoHideSidebar(next),
      onTogglePinned: (next) => setDrawerPinned(next),
      onAddFolder: () => void addFolder(),
      onImportProjectsFromFolder: () => void importProjectsFromFolder(),
      onMarkAllRead: () => void markAllRead(),
    });
  }

  function handleProjectContextMenu(
    project: ProjectSummary,
    event: MouseEvent,
  ): void {
    event.preventDefault();
    event.stopPropagation();
    void showProjectMenu(event, {
      muted: project.muted,
      onRevealInFinder: () => void revealInFinder({ projectId: project.id }),
      onToggleMute: () => void toggleMute(project),
      onRemoveFromApp: () => void removeProject(project),
    });
  }

  function handleFileListContextMenu(
    item: FileRow,
    _index: number,
    event: MouseEvent,
  ): void {
    const ids =
      selectedFileIds.length > 0 && selectedFileIds.includes(item.id)
        ? [...selectedFileIds]
        : [item.id];
    const rows = ids
      .map((id) => findFileRow(id))
      .filter((r): r is FileRow => r !== null);
    const allRead = rows.length > 0 && rows.every((r) => r.status === "read");
    const isAlreadyOpen = panes.some((p) => p.indexedFileId === item.id);

    void showFileListMenu(event, {
      selectedCount: ids.length,
      hasOpenPane: panes.length > 0,
      isAlreadyOpen,
      allRead,
      isPinned: rows.length > 0 && rows.every((r) => Boolean(r.pinned)),
      isArchived: rows.length > 0 && rows.every((r) => Boolean(r.archived)),
      triageOverride:
        item.triageOverride === "decision" || item.triageOverride === "fyi"
          ? item.triageOverride
          : null,
      sortBy,
      onOpen: () => void openFileInPane(item.id, "replace"),
      onOpenBeside: () => void openFileInPane(item.id, "beside"),
      onOpenInSplit: () => void openMultipleInSplit(ids),
      onMarkRead: () => void markFileReadState(ids, true),
      onMarkUnread: () => void markFileReadState(ids, false),
      onTogglePinned: () => void toggleFilePinned(ids),
      onToggleArchived: () => void toggleFileArchived(ids),
      onSetTriage: (level) => void setFileTriageOverride(item.id, level),
      onEditTags: () => void openTagsModal(item.id),
      onOpenInEditor: () => {
        void invoke("open_in_editor", {
          indexedFileId: item.id,
          sessionFileId: null,
        }).catch((err) => {
          globalError = String(err);
        });
      },
      onRevealInFinder: () => void revealInFinder({ fileId: item.id }),
      onCopyPath: () => void copyFilePath(item.id),
      onSortBy: (mode) => void setSortBy(mode),
    });
  }

  function handleReaderContextMenu(paneId: string, event: MouseEvent): void {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane) return;
    const targetEl = event.target as HTMLElement | null;
    const rawLine = targetEl?.closest<HTMLElement>("[data-line-start]")?.dataset.lineStart;
    const parsedLine = rawLine ? Number.parseInt(rawLine, 10) : NaN;
    const jumpLine = Number.isFinite(parsedLine) && parsedLine > 0 ? parsedLine : null;
    void showReaderMenu(event, {
      hasIndexedFile: pane.indexedFileId !== null,
      editMode: pane.editMode,
      jumpLine,
      docFont,
      lineWidth,
      onToggleEditMode: () => void togglePaneEdit(paneId),
      onEditAtLine: (line) => void handleJumpToSourceLine(paneId, line),
      onCheckReality: () => handleToggleReality(paneId),
      onOpenVersionHistory: () => void openCompareViewForPane(paneId),
      onToggleSerifFont: (next) => setDocFont(next),
      onTextSizeLarger: () => setFontSize(displayedFontSize + 1),
      onTextSizeSmaller: () => setFontSize(displayedFontSize - 1),
      onTextSizeReset: () => setFontSize(DEFAULT_FONT_SIZE),
      onSelectLineWidth: (w) => setLineWidth(w),
    });
  }

  function handlePaneToolbarContextMenu(
    paneId: string,
    event: MouseEvent,
  ): void {
    void showPaneToolbarMenu(event, {
      sameWidth: panesSameWidth,
      showPaneNavigator,
      paneCount: panes.length,
      onToggleSameWidth: (next) => {
        panesSameWidth = next;
      },
      onTogglePaneNavigator: (next) => setShowPaneNavigator(next),
      onClosePane: () => requestClosePane(paneId),
      onCloseOthers: () => requestCloseOtherPanes(paneId),
      onCloseAll: () => requestCloseAllPanes(),
    });
  }

  function handlePaneNavigatorContextMenu(event: MouseEvent): void {
    void showPaneNavigatorMenu(event, {
      showPaneNavigator,
      onTogglePaneNavigator: (next) => setShowPaneNavigator(next),
    });
  }

  // Column & drawer splitters (persisted separately per style)
  function startResize(
    which: "sidebar" | "list" | "drawerWidth" | "drawerProjects",
    event: PointerEvent,
  ): void {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const startX = event.clientX;
    const startY = event.clientY;
    const startValue =
      which === "sidebar"
        ? sidebarWidth
        : which === "list"
          ? listWidth
          : which === "drawerWidth"
            ? drawerWidth
            : drawerProjectsHeight;
    resizingCol = which;
    const onMove = (moveEvent: PointerEvent) => {
      if (which === "drawerProjects") {
        drawerProjectsHeight = clampDrawerProjectsHeight(
          startValue + (moveEvent.clientY - startY),
        );
      } else {
        const next = startValue + (moveEvent.clientX - startX);
        if (which === "sidebar") sidebarWidth = clampSidebarWidth(next);
        else if (which === "list") listWidth = clampListWidth(next);
        else drawerWidth = clampDrawerWidth(next);
      }
    };
    const onUp = () => {
      resizingCol = null;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      saveUiPrefs();
      if (which === "sidebar") void persistCoreSettings();
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }

  function resetSplitter(
    which: "sidebar" | "list" | "drawerWidth" | "drawerProjects",
  ): void {
    if (which === "sidebar") {
      sidebarWidth = DEFAULT_SIDEBAR_WIDTH;
      void persistCoreSettings();
    } else if (which === "list") {
      listWidth = DEFAULT_LIST_WIDTH;
    } else if (which === "drawerWidth") {
      drawerWidth = DEFAULT_DRAWER_WIDTH;
    } else {
      drawerProjectsHeight = DEFAULT_DRAWER_PROJECTS_HEIGHT;
    }
    saveUiPrefs();
  }

  function handleSplitterKeydown(
    which: "sidebar" | "list" | "drawerWidth" | "drawerProjects",
    event: KeyboardEvent,
  ): void {
    if (event.key === "Enter" || event.key === "Home") {
      event.preventDefault();
      resetSplitter(which);
      return;
    }
    if (which === "drawerProjects") {
      const deltaY =
        event.key === "ArrowUp" ? -16 : event.key === "ArrowDown" ? 16 : 0;
      if (deltaY === 0) return;
      event.preventDefault();
      drawerProjectsHeight = clampDrawerProjectsHeight(
        drawerProjectsHeight + deltaY,
      );
      saveUiPrefs();
      return;
    }
    const delta =
      event.key === "ArrowLeft" ? -16 : event.key === "ArrowRight" ? 16 : 0;
    if (delta === 0) return;
    event.preventDefault();
    if (which === "sidebar") {
      sidebarWidth = clampSidebarWidth(sidebarWidth + delta);
      void persistCoreSettings();
    } else if (which === "list") {
      listWidth = clampListWidth(listWidth + delta);
      saveUiPrefs();
    } else {
      drawerWidth = clampDrawerWidth(drawerWidth + delta);
      saveUiPrefs();
    }
  }

  // Command palette
  type PaletteItem =
    | { kind: "file"; id: string; hit: SearchHit }
    | { kind: "action"; id: string; label: string; hint: string; run: () => void };

  let paletteActions = $derived.by(() => {
    const base: Array<{
      id: string;
      label: string;
      hint: string;
      run: () => void;
    }> = [
      { id: "act-inbox", label: "Go to Inbox", hint: "", run: () => void switchView("inbox") },
      { id: "act-all", label: "Go to All files", hint: "", run: () => void switchView("all") },
      { id: "act-add", label: "Add a folder", hint: "", run: () => void addFolder() },
      {
        id: "act-import-parent",
        label: "Import projects from a folder",
        hint: "",
        run: () => void importProjectsFromFolder(),
      },
      { id: "act-mark-all", label: "Mark all read", hint: "", run: () => void markAllRead() },
      { id: "act-open", label: "Open file…", hint: "⌘O", run: () => void openFile() },
      {
        id: "act-auto-hide",
        label: autoHideSidebar ? "Disable auto-hide sidebar" : "Enable auto-hide sidebar",
        hint: "",
        run: () => setAutoHideSidebar(!autoHideSidebar),
      },
      {
        id: "act-sort-date",
        label: "Sort files by date",
        hint: sortBy === "date" ? "Active" : "",
        run: () => void setSortBy("date"),
      },
      {
        id: "act-sort-name",
        label: "Sort files by name",
        hint: sortBy === "name" ? "Active" : "",
        run: () => void setSortBy("name"),
      },
      {
        id: "act-sidebar",
        label: sidebarOverlayActive ? "Show sidebar" : "Toggle sidebar",
        hint: "⌘T / ⌘\\",
        run: toggleSidebarOrDrawer,
      },
      { id: "act-settings", label: "Open Settings", hint: "⌘,", run: openSettingsModal },
    ];
    if (selectedFileIds.length >= 2) {
      base.unshift({
        id: "act-open-split",
        label: `Open ${selectedFileIds.length} selected in split`,
        hint: "⌘↩",
        run: () => void openMultipleInSplit(selectedFileIds),
      });
    }
    if (focusedPane && focusedPane.indexedFileId !== null) {
      base.unshift(
        {
          id: "act-history",
          label: "Version history",
          hint: "",
          run: () => void openCompareViewForPane(focusedPane.paneId),
        },
        {
          id: "act-edit",
          label: focusedPane.editMode ? "Close source editor" : "Edit source",
          hint: "⌘E",
          run: () => void togglePaneEdit(focusedPane.paneId),
        },
        {
          id: "act-close-pane",
          label: "Close focused pane",
          hint: "⌘W",
          run: requestCloseFocusedPane,
        },
      );
    }
    const q = paletteQuery.trim().toLowerCase();
    return q ? base.filter((a) => a.label.toLowerCase().includes(q)) : base;
  });

  let paletteItems = $derived<PaletteItem[]>([
    ...paletteHits.map((hit) => ({
      kind: "file" as const,
      id: `file-${hit.fileId}`,
      hit,
    })),
    ...(paletteMode === "files"
      ? []
      : paletteActions.map((a) => ({ kind: "action" as const, ...a }))),
  ]);

  async function handleInternalLinkClick(
    paneId: string,
    target: string,
    _anchor: string | null,
    newPane: boolean,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) {
      paneNotice = "File not found";
      return;
    }
    try {
      const targetId = await invoke<number | null>("resolve_relative_link", {
        indexedFileId: pane.indexedFileId,
        rawTarget: target,
      });
      if (targetId === null) {
        updatePane(paneId, { errorMsg: "File not found" });
        return;
      }
      if (newPane) {
        await openFileInPane(targetId, "beside");
      } else {
        await openFileInPane(targetId, "replace");
      }
    } catch {
      updatePane(paneId, { errorMsg: "File not found" });
    }
  }

  async function handleToggleCheckbox(
    paneId: string,
    taskIndex: number,
  ): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || pane.indexedFileId === null) return;
    if (!pane.diskHash) {
      await reloadPaneDocument(paneId, true);
      updatePane(paneId, {
        errorMsg: "File changed on disk. Reloaded without saving.",
      });
      return;
    }
    try {
      const resp = await invoke<SaveFileResponse>("toggle_task_checkbox", {
        fileId: pane.indexedFileId,
        taskIndex,
        expectedHash: pane.diskHash,
      });
      if (resp.status === "conflict") {
        await reloadPaneDocument(paneId, true);
        updatePane(paneId, {
          errorMsg: "File changed on disk. Reloaded without saving.",
        });
        return;
      }
      updatePane(paneId, { diskHash: resp.newHash });
      await reloadPaneDocument(paneId, true);
    } catch (err) {
      await reloadPaneDocument(paneId, true);
      updatePane(paneId, { errorMsg: String(err) });
    }
  }

  async function handleExportHtml(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || (!pane.indexedFileId && !pane.sessionFileId)) return;
    try {
      const saved = await invoke<boolean>("export_document_html", {
        indexedFileId: pane.indexedFileId,
        sessionFileId: pane.sessionFileId,
      });
      if (saved) {
        paneNotice = `Exported ${pane.fileName} as HTML.`;
      }
    } catch (err) {
      globalError = String(err);
    }
  }

  async function handlePrintDocument(paneId?: string): Promise<void> {
    if (paneId) {
      focusedPaneId = paneId;
      await tick();
    }
    try {
      await invoke("print_document");
    } catch (err) {
      globalError = String(err);
    }
  }

  async function handleCopyRichText(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane?.document) return;
    const html =
      pane.document.mode === "markdown"
        ? pane.document.html
        : `<pre>${pane.document.plainText.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")}</pre>`;
    const plain =
      pane.document.mode === "markdown"
        ? pane.document.html.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim()
        : pane.document.plainText;
    try {
      if (typeof ClipboardItem !== "undefined" && navigator.clipboard?.write) {
        await navigator.clipboard.write([
          new ClipboardItem({
            "text/html": new Blob([html], { type: "text/html" }),
            "text/plain": new Blob([plain], { type: "text/plain" }),
          }),
        ]);
      } else {
        await navigator.clipboard.writeText(plain);
      }
      paneNotice = "Copied as rich text.";
    } catch (err) {
      globalError = `Could not copy rich text: ${String(err)}`;
    }
  }

  async function handleExportPdf(paneId: string): Promise<void> {
    const pane = panes.find((p) => p.paneId === paneId);
    if (!pane || (!pane.indexedFileId && !pane.sessionFileId)) return;
    try {
      const saved = await invoke<boolean>("export_document_pdf", {
        indexedFileId: pane.indexedFileId,
        sessionFileId: pane.sessionFileId,
      });
      if (saved) {
        paneNotice = `Exported ${pane.fileName} as PDF.`;
      }
    } catch (err) {
      globalError = String(err);
    }
  }

  function handlePaneShareMenu(paneId: string, event: MouseEvent): void {
    const pane = panes.find((p) => p.paneId === paneId);
    void showShareMenu(event, {
      canExport: Boolean(pane?.document),
      onExportHtml: () => void handleExportHtml(paneId),
      onExportPdf: () => void handleExportPdf(paneId),
      onPrint: () => void handlePrintDocument(paneId),
      onCopyRichText: () => void handleCopyRichText(paneId),
    });
  }

  function handleToggleOutline(paneId: string): void {
    updatePane(paneId, (p) => ({ ...p, showOutline: !p.showOutline }));
  }

  function fuzzyScore(query: string, text: string): number {
    const q = query.toLowerCase();
    const t = text.toLowerCase();
    if (!q) return 1;
    let qi = 0;
    let score = 0;
    let streak = 0;
    for (let ti = 0; ti < t.length && qi < q.length; ti++) {
      if (t[ti] === q[qi]) {
        qi += 1;
        streak += 1;
        score += 10 + streak * 4 + (ti === 0 || t[ti - 1] === "/" || t[ti - 1] === "-" ? 6 : 0);
      } else {
        streak = 0;
      }
    }
    return qi === q.length ? score - t.length * 0.05 : -1;
  }

  function openPalette(mode: "search" | "files" = "search"): void {
    settingsOpen = false;
    paletteMode = mode;
    paletteOpen = true;
    paletteQuery = "";
    paletteIndex = 0;
    if (mode === "files") {
      runQuickOpenFuzzy("");
    } else {
      void runPaletteSearch("");
    }
    void tick().then(() => paletteInputEl?.focus());
  }

  function runQuickOpenFuzzy(q: string): void {
    const scored = allFiles
      .map((f) => {
        const sName = fuzzyScore(q, f.fileName);
        const sPath = fuzzyScore(q, `${f.projectName}/${f.relPath}`);
        const score = Math.max(sName >= 0 ? sName + 25 : -1, sPath);
        return { f, score };
      })
      .filter((x) => x.score >= 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 40);
    paletteHits = scored.map(({ f }) => ({
      fileId: f.id,
      projectId: f.projectId,
      projectName: f.projectName,
      relPath: f.relPath,
      fileName: f.fileName,
      snippet: "",
      status: f.status,
    }));
    paletteIndex = 0;
  }

  function closePalette(): void {
    paletteOpen = false;
    paletteQuery = "";
    paletteHits = [];
    if (paletteTimer) {
      clearTimeout(paletteTimer);
      paletteTimer = null;
    }
  }

  function schedulePaletteSearch(nextQuery: string): void {
    paletteQuery = nextQuery;
    paletteIndex = 0;
    if (paletteTimer) clearTimeout(paletteTimer);
    if (paletteMode === "files") {
      runQuickOpenFuzzy(nextQuery);
      return;
    }
    paletteTimer = setTimeout(() => {
      paletteTimer = null;
      void runPaletteSearch(nextQuery);
    }, 100);
  }

  async function runPaletteSearch(q: string): Promise<void> {
    const seq = ++paletteSeq;
    const trimmed = q.trim();
    if (!trimmed) {
      paletteHits = [];
      return;
    }
    const tagMatch = /^tag:([a-z0-9_-]*)$/i.exec(trimmed);
    if (tagMatch) {
      const needle = tagMatch[1].toLowerCase();
      paletteHits = allFiles
        .filter((f) =>
          (f.tags ?? []).some((t) =>
            needle ? t.toLowerCase().includes(needle) : true,
          ),
        )
        .slice(0, 40)
        .map((f) => ({
          fileId: f.id,
          projectId: f.projectId,
          projectName: f.projectName,
          relPath: f.relPath,
          fileName: f.fileName,
          snippet: (f.tags ?? []).map((t) => `#${t}`).join(" "),
          status: f.status,
        }));
      paletteIndex = 0;
      return;
    }
    try {
      const hits = await invoke<SearchHit[]>("search_files", {
        query: trimmed,
      });
      if (seq === paletteSeq) {
        paletteHits = hits;
        paletteIndex = 0;
      }
    } catch {
      if (seq === paletteSeq) paletteHits = [];
    }
  }

  function executePaletteItem(
    item: PaletteItem,
    mode: "replace" | "beside" = "replace",
  ): void {
    closePalette();
    if (item.kind === "file") {
      void openFileInPane(item.hit.fileId, mode, {
        projectName: item.hit.projectName,
        relPath: item.hit.relPath,
        fileName: item.hit.fileName,
      });
    } else {
      item.run();
    }
  }

  function handlePaletteKeydown(event: KeyboardEvent): void {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (paletteItems.length > 0) {
        paletteIndex = (paletteIndex + 1) % paletteItems.length;
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (paletteItems.length > 0) {
        paletteIndex = (paletteIndex - 1 + paletteItems.length) % paletteItems.length;
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      const item = paletteItems[paletteIndex];
      if (item) {
        executePaletteItem(
          item,
          event.metaKey || event.ctrlKey ? "beside" : "replace",
        );
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      closePalette();
    }
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return (
      tag === "INPUT" ||
      tag === "TEXTAREA" ||
      tag === "SELECT" ||
      target.isContentEditable
    );
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (pendingRecreateRestore !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        pendingRecreateRestore = null;
      }
      return;
    }
    if (pendingDiscard !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        pendingDiscard = null;
      }
      return;
    }
    if (confirmDeleteAllHistory) {
      if (event.key === "Escape") {
        event.preventDefault();
        confirmDeleteAllHistory = false;
      }
      return;
    }
    if (compareOpen) {
      return;
    }

    if (event.key === "Escape") {
      if (pendingUrl !== null) {
        event.preventDefault();
        closeLinkModal();
        return;
      }
      if (importDiscovery) {
        event.preventDefault();
        cancelImportDiscovery();
        return;
      }
      if (paletteOpen) {
        event.preventDefault();
        closePalette();
        return;
      }
      if (focusMode) {
        event.preventDefault();
        focusMode = false;
        return;
      }
      if (settingsOpen) {
        event.preventDefault();
        settingsOpen = false;
        return;
      }
      if (taskViewOpen) {
        event.preventDefault();
        setTaskViewOpen(false);
        return;
      }
      if (focusedPane?.editMode) {
        event.preventDefault();
        void togglePaneEdit(focusedPane.paneId);
        return;
      }
      if (focusedPane?.showDiff) {
        event.preventDefault();
        updatePane(focusedPane.paneId, { showDiff: false });
        return;
      }
      if (drawerOverlayShown) {
        event.preventDefault();
        if (
          document.activeElement instanceof HTMLElement &&
          sidebarEl?.contains(document.activeElement)
        ) {
          document.activeElement.blur();
        }
        autoHideCtrl?.hideNow();
        return;
      }
    }

    if (event.metaKey || event.ctrlKey) {
      const key = event.key;
      if (key === ",") {
        event.preventDefault();
        if (settingsOpen) settingsOpen = false;
        else openSettingsModal();
        return;
      }
      if (key.toLowerCase() === "w" && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        requestCloseFocusedPane();
        return;
      }
      if (key.toLowerCase() === "w" && !event.shiftKey && event.altKey) {
        event.preventDefault();
        requestCloseAllPanes();
        return;
      }
      if (key === "Enter" && !event.shiftKey && !event.altKey) {
        if (selectedFileIds.length >= 2) {
          event.preventDefault();
          void openMultipleInSplit(selectedFileIds);
        } else if (visibleFiles[selectedIndex]) {
          event.preventDefault();
          void openFileInPane(visibleFiles[selectedIndex].id, "beside");
        }
        return;
      }
      if (key.toLowerCase() === "e" && !event.shiftKey && !event.altKey) {
        if (focusedPane && focusedPane.indexedFileId !== null) {
          event.preventDefault();
          void togglePaneEdit(focusedPane.paneId);
        }
        return;
      }
      if (key.toLowerCase() === "k" && !event.shiftKey) {
        event.preventDefault();
        if (paletteOpen && paletteMode === "search") closePalette();
        else openPalette("search");
        return;
      }
      if (key.toLowerCase() === "p" && event.shiftKey && !event.altKey) {
        if (focusedPane?.document) {
          event.preventDefault();
          void handlePrintDocument(focusedPane.paneId);
        }
        return;
      }
      if (key.toLowerCase() === "p" && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        if (paletteOpen && paletteMode === "files") closePalette();
        else openPalette("files");
        return;
      }
      if (key.toLowerCase() === "l" && event.shiftKey && !event.altKey) {
        if (focusedPane) {
          event.preventDefault();
          handleToggleOutline(focusedPane.paneId);
        }
        return;
      }
      if (key.toLowerCase() === "c" && event.shiftKey && !event.altKey) {
        if (focusedPane && focusedPane.indexedFileId !== null) {
          event.preventDefault();
          handleToggleReality(focusedPane.paneId);
        }
        return;
      }
      if (key.toLowerCase() === "a" && event.shiftKey && !event.altKey) {
        if (focusedPane?.activeReview) {
          event.preventDefault();
          void handleSubmitReviewDecision(focusedPane.paneId, "approved", null);
          return;
        }
      }
      if (key.toLowerCase() === "s" && event.shiftKey && !event.altKey) {
        if (focusedPane?.activeReview) {
          event.preventDefault();
          void handleSubmitReviewDecision(focusedPane.paneId, "changes_requested", null);
          return;
        }
      }
      if (key.toLowerCase() === "f" && event.shiftKey && !event.altKey) {
        event.preventDefault();
        focusMode = !focusMode;
        return;
      }
      if (key === "=" || key === "+") {
        event.preventDefault();
        setFontSize(displayedFontSize + 1);
        return;
      }
      if (key === "-") {
        event.preventDefault();
        setFontSize(displayedFontSize - 1);
        return;
      }
      if (key === "0") {
        event.preventDefault();
        setFontSize(DEFAULT_FONT_SIZE);
        return;
      }
      if (key === "\\" || (key.toLowerCase() === "t" && !event.shiftKey && !event.altKey)) {
        event.preventDefault();
        toggleSidebarOrDrawer();
        return;
      }
      if (key.toLowerCase() === "o" && !event.shiftKey) {
        event.preventDefault();
        void openFile();
        return;
      }
      if (key.toLowerCase() === "o" && event.shiftKey && !event.altKey) {
        if (panes.length >= 3 && !compareOpen) {
          event.preventDefault();
          setTaskViewOpen(!taskViewOpen);
        }
        return;
      }
      if (key.toLowerCase() === "d" && event.shiftKey && !event.altKey) {
        event.preventDefault();
        perfOverlayOpen = !perfOverlayOpen;
        return;
      }
      if (!event.shiftKey && !event.altKey && key >= "1" && key <= "9") {
        const idx = Number(key) - 1;
        const target = panes[idx];
        if (target && !compareOpen) {
          event.preventDefault();
          jumpToPane(target.paneId);
        }
        return;
      }
      if (
        key.toLowerCase() === "r" &&
        !event.shiftKey &&
        focusedPane &&
        !focusedPane.editMode
      ) {
        event.preventDefault();
        void reloadPaneDocument(focusedPane.paneId, true);
        return;
      }
      return;
    }

    if (
      focusedPane?.editMode ||
      guideOpen ||
      paletteOpen ||
      settingsOpen ||
      pendingUrl !== null ||
      isEditableTarget(event.target)
    ) {
      return;
    }

    if (event.key === "j") {
      if (visibleFiles.length > 0) {
        event.preventDefault();
        selectedIndex = Math.min(visibleFiles.length - 1, selectedIndex + 1);
      }
    } else if (event.key === "k") {
      if (visibleFiles.length > 0) {
        event.preventDefault();
        selectedIndex = Math.max(0, selectedIndex - 1);
      }
    } else if (event.key === "Enter" && visibleFiles.length > 0) {
      const focusedEl = document.activeElement;
      if (
        focusedEl &&
        (focusedEl.tagName === "BUTTON" || focusedEl.tagName === "A")
      ) {
        return;
      }
      const item = visibleFiles[selectedIndex];
      if (item) {
        event.preventDefault();
        void openFileInPane(item.id, "replace");
      }
    } else if (event.key === "u") {
      const targetId =
        focusedPane?.indexedFileId ?? visibleFiles[selectedIndex]?.id ?? null;
      if (targetId !== null) {
        event.preventDefault();
        void markFileReadState([targetId], false);
      }
    } else if (event.key === "e") {
      if (focusedPane) {
        event.preventDefault();
        void openExternalForPane(focusedPane.paneId);
      }
    } else if (event.key === "d" && focusedPane?.diff?.hunkCount) {
      event.preventDefault();
      void handlePaneToggleDiff(focusedPane.paneId);
    } else if (event.key === "D" && event.shiftKey) {
      const targetId =
        focusedPane?.indexedFileId ?? visibleFiles[selectedIndex]?.id ?? null;
      if (targetId !== null) {
        event.preventDefault();
        void cycleFileTriage(targetId);
      }
    } else if (event.key === "n" && focusedPane?.diff?.hunkCount) {
      event.preventDefault();
      handlePaneJumpHunk(focusedPane.paneId, 1);
    } else if (event.key === "p" && focusedPane?.showDiff && focusedPane?.diff?.hunkCount) {
      event.preventDefault();
      handlePaneJumpHunk(focusedPane.paneId, -1);
    } else if (event.key === "p") {
      const targetId =
        visibleFiles[selectedIndex]?.id ?? focusedPane?.indexedFileId ?? null;
      if (targetId !== null) {
        event.preventDefault();
        void toggleFilePinned([targetId]);
      }
    } else if (event.key === "a") {
      const targetId =
        visibleFiles[selectedIndex]?.id ?? focusedPane?.indexedFileId ?? null;
      if (targetId !== null) {
        event.preventDefault();
        void toggleFileArchived([targetId]);
      }
    } else if (event.key === "t") {
      const targetId =
        focusedPane?.indexedFileId ?? visibleFiles[selectedIndex]?.id ?? null;
      if (targetId !== null) {
        event.preventDefault();
        void openTagsModal(targetId);
      }
    } else if (
      event.key === "r" &&
      !event.shiftKey &&
      focusedPane &&
      focusedPane.indexedFileId !== null &&
      (focusedPane.diff?.hunkCount ?? 0) > 0
    ) {
      event.preventDefault();
      void handlePaneMarkReviewed(focusedPane.paneId);
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet sidebarFooter()}
  <div class="sidebar-footer" role="presentation" oncontextmenu={handleSidebarContextMenu}>
    <button
      type="button"
      class="sidebar-row footer-add"
      onclick={() => void addFolder()}
      aria-label="Add folder"
      data-tooltip
    >
      <span class="sidebar-row-label">
        <FolderPlus size={16} strokeWidth={1.75} />
        <span>Add folder</span>
      </span>
    </button>
    <button
      type="button"
      class="icon-btn"
      onclick={() => void importProjectsFromFolder()}
      disabled={importDiscovering}
      aria-label="Import projects from a folder"
      data-tooltip
    >
      <FolderTree size={16} strokeWidth={1.75} />
    </button>
    <button
      type="button"
      class="icon-btn"
      onclick={openSettingsModal}
      aria-label="Settings"
      data-tooltip
    >
      <Settings size={16} strokeWidth={1.75} />
    </button>
  </div>
{/snippet}

{#snippet sidebarContent()}
  <div
    class={["top-row", "sidebar-top", { "win-left-align": IS_WINDOWS }]}
    data-tauri-drag-region
  >
    <button
      type="button"
      class="icon-btn"
      data-sidebar-toggle
      onclick={toggleSidebarOrDrawer}
      aria-label="Toggle sidebar"
      title={`Toggle sidebar (${formatShortcut("T")} / ${formatShortcut("\\")})`}
      data-tooltip
    >
      <PanelLeft size={16} strokeWidth={1.75} />
    </button>
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <nav
    class="sidebar-nav"
    aria-label="Views"
    oncontextmenu={handleSidebarContextMenu}
  >
    <button
      type="button"
      class={["sidebar-row", { selected: viewMode === "inbox" }]}
      onclick={() => void switchView("inbox")}
    >
      <span class="sidebar-row-label">
        <Inbox size={16} strokeWidth={1.75} />
        <span>Inbox</span>
      </span>
      {#if totalInboxCount > 0}
        <span class="row-count">{totalInboxCount}</span>
      {/if}
    </button>

    <button
      type="button"
      class={["sidebar-row", { selected: viewMode === "all" }]}
      onclick={() => void switchView("all")}
    >
      <span class="sidebar-row-label">
        <Files size={16} strokeWidth={1.75} />
        <span>All files</span>
      </span>
    </button>

    {#if projects.length > 0}
      <div class="section-label">Projects</div>
      <div class="projects-group">
        {#each projects as project (project.id)}
          <div class="project-row-wrap">
            <button
              type="button"
              class={[
                "sidebar-row",
                { selected: viewMode === project.id, muted: project.muted },
              ]}
              onclick={() => void switchView(project.id)}
              oncontextmenu={(e) => handleProjectContextMenu(project, e)}
              title={project.name}
            >
              <span class="sidebar-row-label">
                <Folder size={16} strokeWidth={1.75} />
                <span class="truncate">{project.name}</span>
              </span>
              {#if !project.muted && project.unreadCount + project.changedCount > 0}
                <span class="row-count">
                  {project.unreadCount + project.changedCount}
                </span>
              {/if}
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </nav>

  {@render sidebarFooter()}
{/snippet}

{#snippet drawerContent()}
  <div
    class={["top-row", "drawer-top", { "win-left-align": IS_WINDOWS }]}
    data-tauri-drag-region
  >
    <div class="drawer-top-actions">
      {#if autoHideSidebar}
        <button
          type="button"
          class={["icon-btn", { active: drawerPinned }]}
          onclick={() => setDrawerPinned(!drawerPinned)}
          aria-label={drawerPinned ? "Unpin drawer" : "Pin drawer"}
          aria-pressed={drawerPinned}
          title={drawerPinned ? "Unpin drawer" : "Pin drawer open"}
          data-tooltip
        >
          {#if drawerPinned}
            <PinOff size={16} strokeWidth={1.75} />
          {:else}
            <Pin size={16} strokeWidth={1.75} />
          {/if}
        </button>
      {/if}
      <button
        type="button"
        class="icon-btn"
        data-sidebar-toggle
        onclick={toggleSidebarOrDrawer}
        aria-label="Toggle sidebar"
        title={`Toggle sidebar (${formatShortcut("T")} / ${formatShortcut("\\")})`}
        data-tooltip
      >
        <PanelLeft size={16} strokeWidth={1.75} />
      </button>
    </div>
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <nav
    class="drawer-switcher"
    style:height={`${drawerProjectsHeight}px`}
    aria-label="Views"
    oncontextmenu={handleSidebarContextMenu}
  >
    <button
      type="button"
      class={["sidebar-row", { selected: viewMode === "inbox" }]}
      onclick={() => void switchView("inbox")}
    >
      <span class="sidebar-row-label">
        <Inbox size={16} strokeWidth={1.75} />
        <span>Inbox</span>
      </span>
      {#if totalInboxCount > 0}
        <span class="row-count">{totalInboxCount}</span>
      {/if}
    </button>

    <button
      type="button"
      class={["sidebar-row", { selected: viewMode === "all" }]}
      onclick={() => void switchView("all")}
    >
      <span class="sidebar-row-label">
        <Files size={16} strokeWidth={1.75} />
        <span>All files</span>
      </span>
    </button>

    {#if projects.length > 0}
      <div class="section-label">Projects</div>
      <div class="projects-group">
        {#each projects as project (project.id)}
          <div class="project-row-wrap">
            <button
              type="button"
              class={[
                "sidebar-row",
                { selected: viewMode === project.id, muted: project.muted },
              ]}
              onclick={() => void switchView(project.id)}
              oncontextmenu={(e) => handleProjectContextMenu(project, e)}
              title={project.name}
            >
              <span class="sidebar-row-label">
                <Folder size={16} strokeWidth={1.75} />
                <span class="truncate">{project.name}</span>
              </span>
              {#if !project.muted && project.unreadCount + project.changedCount > 0}
                <span class="row-count">
                  {project.unreadCount + project.changedCount}
                </span>
              {/if}
            </button>
          </div>
        {/each}
      </div>
    {/if}

  </nav>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class={["divider-h", { active: resizingCol === "drawerProjects" }]}
    role="separator"
    aria-orientation="horizontal"
    aria-label="Resize projects and files"
    aria-valuemin={MIN_DRAWER_PROJECTS_HEIGHT}
    aria-valuemax={MAX_DRAWER_PROJECTS_HEIGHT}
    aria-valuenow={drawerProjectsHeight}
    tabindex="0"
    onpointerdown={(e) => startResize("drawerProjects", e)}
    ondblclick={() => resetSplitter("drawerProjects")}
    onkeydown={(e) => handleSplitterKeydown("drawerProjects", e)}
  ></div>

  <section class="drawer-files" aria-label="File list">
    <div class="drawer-files-header">
      <span class="drawer-files-title">{listHeaderTitle}</span>
      {#if visibleFiles.length > 0}
        <span class="top-count">{visibleFiles.length}</span>
      {/if}
      {#if totalInboxCount > 0 && viewMode !== "all"}
        <button
          type="button"
          class="icon-btn"
          onclick={() => void markAllRead()}
          aria-label="Mark all read"
          data-tooltip
        >
          <CheckCheck size={16} strokeWidth={1.75} />
        </button>
      {/if}
    </div>

    {#if projects.length === 0}
      <div class="list-empty">
        <span class="muted-text">No folders</span>
      </div>
    {:else if viewMode === "inbox"}
      <ChangesTimeline
        entries={timelineEntries}
        selectedFileId={focusedPane?.indexedFileId ?? null}
        translucent={listTranslucent}
        onOpenFile={(fileId) => void openFileInPane(fileId, "replace", undefined, true)}
        onOpenVersionCompare={openVersionCompareFromTimeline}
        onMarkReviewed={(fileId) => void markTimelineFileReviewed(fileId)}
        onMarkAllReviewed={() => void markAllRead()}
      />
    {:else if visibleFiles.length === 0}
      <div class="list-empty">
        <span class="muted-text">No Markdown files</span>
      </div>
    {:else}
      <VirtualList
        items={visibleFiles}
        {selectedIndex}
        activeFileId={focusedPane?.indexedFileId ?? null}
        selectedIds={selectedFileIds}
        {selectionAnchorIndex}
        density={rowDensity}
        inProjectView={typeof viewMode === "number"}
        {groupStacks}
        onSelect={(idx) => (selectedIndex = idx)}
        onSelectionChange={(ids, anchor) => {
          selectedFileIds = ids;
          selectionAnchorIndex = anchor;
        }}
        onOpen={(fileId) => void openFileInPane(fileId, "replace")}
        onOpenDiff={(fileId) =>
          void openFileInPane(fileId, "replace", undefined, true)}
        onRowContextMenu={handleFileListContextMenu}
        onDropOpenFiles={handleDropOpenFiles}
        onDragStateChange={(st) => (fileDragState = st)}
      />
    {/if}
  </section>

  {@render sidebarFooter()}
{/snippet}

{#snippet paneCardHeader(ctx: TiledHeaderContext<DocumentPaneState, string>)}
  <DocumentPane
    pane={ctx.item}
    isFocused={ctx.isActive}
    isMinimized={false}
    isMaximized={ctx.isMaximized}
    isHiddenByMax={maximizedPaneId !== null && !ctx.isMaximized}
    {stripRootEl}
    fontSize={effectivePaneFontSize(ctx.item)}
    {docFontStack}
    {lineWidth}
    {docLineHeight}
    {paragraphSpacing}
    {codeWordWrap}
    {preferredDiffMode}
    {editorTabSize}
    {editorWordWrap}
    historyBackupAvailable={historyStatus.enabled && historyStatus.healthy}
    {docRenderKey}
    {copiedFeedback}
    translucent={readerTranslucent}
    {vimMode}
    {showStatsFooter}
    {expandFrontMatter}
    {interactiveCheckboxes}
    {showProvenanceBar}
    onToggleReality={handleToggleReality}
    onRefreshReality={(id) => void runRealityCheckForPane(id, true)}
    onJumpToSourceLine={(id, line) => void handleJumpToSourceLine(id, line)}
    onJumpLineConsumed={(id) => updatePane(id, { pendingJumpLine: null })}
    onSetDiffViewMode={(id, mode) => void handleSetDiffViewMode(id, mode)}
    onRevertHunk={(id, idx, confirmNoBackup) =>
      void handleRevertDiffHunk(id, idx, confirmNoBackup)}
    onSubmitReview={(id, decision, note) =>
      void handleSubmitReviewDecision(id, decision, note)}
    onDragPointerDown={ctx.startDragReorder}
    onDragPointerMove={ctx.moveDragReorder}
    onDragPointerUp={ctx.endDragReorder}
    onDragPointerCancel={ctx.endDragReorder}
    onDragKeyDown={ctx.handleGripKeydown}
    onFocus={(id) => {
      focusedPaneId = id;
    }}
    onBack={handlePaneBack}
    onForward={handlePaneForward}
    onToggleDiff={(id) => void handlePaneToggleDiff(id)}
    onToggleEdit={(id) => void togglePaneEdit(id)}
    onToggleOutline={handleToggleOutline}
    onOpenHistory={(id) => void openCompareViewForPane(id)}
    onShare={handlePaneShareMenu}
    onToggleCheckbox={(id, idx) => void handleToggleCheckbox(id, idx)}
    onInternalLinkClick={(id, target, anchor, newPane) =>
      void handleInternalLinkClick(id, target, anchor, newPane)}
    onOpenExternal={(id) => void openExternalForPane(id)}
    onToggleMaximize={togglePaneMaximize}
    onMinimize={togglePaneMinimize}
    onClose={requestClosePane}
    onToolbarContextMenu={handlePaneToolbarContextMenu}
    onBodyContextMenu={handleReaderContextMenu}
    onScrollTopChange={(id, top) => updatePane(id, { scrollTop: top })}
    onBecameVisible={(fid) => void handlePaneBecameVisible(fid)}
    onDismissError={(id) => updatePane(id, { errorMsg: null })}
    onOpenFile={() => void openFile()}
    onJumpHunk={handlePaneJumpHunk}
    onExpandDiffRun={handlePaneExpandDiffRun}
    onDiffLineClick={handlePaneDiffLineClick}
    onMarkReviewed={(id) => void handlePaneMarkReviewed(id)}
    onDocumentClick={handleDocumentClick}
    onEnhanceRendered={(el, p) => void enhanceRenderedArticle(el, p)}
    onEditorDirtyChange={(id, dirty) => updatePane(id, { editorDirty: dirty })}
    onEditorContentChange={(id, text) => {
      updatePane(id, { editorCurrentText: text });
      schedulePanePreview(id, text);
    }}
    onEditorSave={(id, content, expectedHash) =>
      void handlePaneSave(id, content, expectedHash)}
    onEditorTakeTheirs={(id) => void handlePaneTakeTheirs(id)}
    onEditorCompareConflict={(id) => void openCompareViewForPane(id)}
    onEditorTogglePreview={handlePaneTogglePreview}
    onEditorClose={(id) => void togglePaneEdit(id)}
    onEditorPreviewClick={(e) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest(".editor-preview-doc a")) {
        void handleDocumentClick(e);
      }
    }}
    onDismissEditorNotice={(id) => updatePane(id, { editorNotice: null })}
    onCloseComments={(id) => updatePane(id, { showComments: false, commentDraft: null })}
    onCopyComments={(id) => void handlePaneCopyComments(id)}
    onCommentDraftChange={(id, body) =>
      updatePane(id, (p) =>
        p.commentDraft ? { ...p, commentDraft: { ...p.commentDraft, body } } : p,
      )}
    onCancelCommentDraft={(id) => updatePane(id, { commentDraft: null })}
    onSubmitComment={(id) => void handlePaneSubmitComment(id)}
    onToggleCommentResolved={(id, c) =>
      void handlePaneToggleCommentResolved(id, c)}
    onDeleteComment={(id, cid) => void handlePaneDeleteComment(id, cid)}
  />
{/snippet}

{#snippet paneCardBody()}{/snippet}

{#snippet paneMinimizedContent(ctx: { item: DocumentPaneState })}
  <span class="minimized-label">
    {formatDisplayFileName(
      ctx.item.fileName,
      ctx.item.relPath,
      ctx.item.projectName,
    )}
  </span>
{/snippet}

{#snippet fileListPanel(showTrafficInset: boolean, showToggleBtn: boolean)}
  <section
    class={["col-list", { translucent: listTranslucent }]}
    style:width={`${listWidth}px`}
    aria-label="File list"
  >
    <div
      class={[
        "top-row",
        "list-top",
        { "traffic-inset": !IS_WINDOWS && showTrafficInset },
      ]}
      data-tauri-drag-region
    >
      {#if showToggleBtn}
        <button
          type="button"
          class="icon-btn"
          data-sidebar-toggle
          onclick={toggleSidebarOrDrawer}
          aria-label="Toggle sidebar"
          title={`Toggle sidebar (${formatShortcut("T")} / ${formatShortcut("\\")})`}
          data-tooltip
        >
          <PanelLeft size={16} strokeWidth={1.75} />
        </button>
      {/if}
      <span class="top-title" data-tauri-drag-region>{listHeaderTitle}</span>
      {#if visibleFiles.length > 0}
        <span class="top-count" data-tauri-drag-region>
          {visibleFiles.length}
        </span>
      {/if}
      {#if totalInboxCount > 0 && viewMode !== "all"}
        <button
          type="button"
          class="icon-btn"
          onclick={() => void markAllRead()}
          aria-label="Mark all read"
          data-tooltip
        >
          <CheckCheck size={16} strokeWidth={1.75} />
        </button>
      {/if}
    </div>

    {#if projects.length === 0}
      <div class="list-empty">
        <span class="muted-text">No folders</span>
      </div>
    {:else if viewMode === "inbox" && listFilter === "all" && !activeTagFilter}
      <div class="filter-strip" role="tablist" aria-label="Filter files">
        {#each [
          ["all", "All"],
          ["decision", decisionCount > 0 ? `Decision ${decisionCount}` : "Decision"],
          ["fyi", "FYI"],
          ["pinned", "Pinned"],
          ["archived", "Archived"],
        ] as [id, label] (id)}
          <button
            type="button"
            role="tab"
            aria-selected={listFilter === id}
            class={["filter-pill", { active: listFilter === id }]}
            onclick={() => {
              listFilter = id as typeof listFilter;
              selectedIndex = 0;
            }}
          >
            {label}
          </button>
        {/each}
      </div>
      <ChangesTimeline
        entries={timelineEntries}
        selectedFileId={focusedPane?.indexedFileId ?? null}
        translucent={listTranslucent}
        onOpenFile={(fileId) => void openFileInPane(fileId, "replace", undefined, true)}
        onOpenVersionCompare={openVersionCompareFromTimeline}
        onMarkReviewed={(fileId) => void markTimelineFileReviewed(fileId)}
        onMarkAllReviewed={() => void markAllRead()}
      />
    {:else}
      <div class="filter-strip" role="tablist" aria-label="Filter files">
        {#each [
          ["all", "All"],
          ["decision", decisionCount > 0 ? `Decision ${decisionCount}` : "Decision"],
          ["fyi", "FYI"],
          ["pinned", "Pinned"],
          ["archived", "Archived"],
        ] as [id, label] (id)}
          <button
            type="button"
            role="tab"
            aria-selected={listFilter === id}
            class={["filter-pill", { active: listFilter === id }]}
            onclick={() => {
              listFilter = id as typeof listFilter;
              selectedIndex = 0;
            }}
          >
            {label}
          </button>
        {/each}
        {#if activeTagFilter}
          <button
            type="button"
            class="filter-pill active"
            onclick={() => (activeTagFilter = null)}
            title="Clear tag filter"
          >
            #{activeTagFilter} ×
          </button>
        {/if}
      </div>
      {#if visibleFiles.length === 0}
        <div class="list-empty">
          <span class="muted-text">No matching Markdown files</span>
        </div>
      {:else}
        <VirtualList
          items={visibleFiles}
          {selectedIndex}
          activeFileId={focusedPane?.indexedFileId ?? null}
          selectedIds={selectedFileIds}
          {selectionAnchorIndex}
          density={rowDensity}
          inProjectView={typeof viewMode === "number"}
          {groupStacks}
          onSelect={(idx) => (selectedIndex = idx)}
          onSelectionChange={(ids, anchor) => {
            selectedFileIds = ids;
            selectionAnchorIndex = anchor;
          }}
          onOpen={(fileId) => void openFileInPane(fileId, "replace")}
          onOpenDiff={(fileId) =>
            void openFileInPane(fileId, "replace", undefined, true)}
          onRowContextMenu={handleFileListContextMenu}
          onDropOpenFiles={handleDropOpenFiles}
          onDragStateChange={(st) => (fileDragState = st)}
        />
      {/if}
    {/if}
  </section>
{/snippet}

<div
  class={[
    "workspace",
    {
      resizing: resizingCol !== null && resizingCol !== "drawerProjects",
      "resizing-row": resizingCol === "drawerProjects",
      hidden: compareOpen,
      "focus-mode": focusMode,
    },
  ]}
  style={`--bg-alpha: ${bgOpacity}%;`}
>
  {#if sidebarOverlayActive}
    <!-- Invisible left-edge hover trigger for auto-hide (Classic or Combined) -->
    <div
      class="sidebar-edge-trigger"
      role="presentation"
      onpointerenter={() => autoHideCtrl?.enterEdge()}
      onpointerleave={() => autoHideCtrl?.leaveEdge()}
    ></div>

    {#if sidebarStyle === "combined"}
      <aside
        class={[
          "col-drawer",
          "drawer-overlay",
          { shown: drawerOverlayShown, translucent: drawerTranslucent },
        ]}
        style:width={`${drawerWidth}px`}
        aria-label="Navigation drawer"
        aria-hidden={!drawerOverlayShown}
        inert={!drawerOverlayShown}
        bind:this={sidebarEl}
        onpointerenter={() => autoHideCtrl?.enterDrawer()}
        onpointerleave={() => {
          if (!fileDragState.active) autoHideCtrl?.leaveDrawer();
        }}
        onpointerdown={() => autoHideCtrl?.clearKeyboardFocus()}
        onfocusin={(e) => {
          if (matchesFocusVisible(e.target)) {
            autoHideCtrl?.setKeyboardFocus(true);
          }
        }}
        onfocusout={(e) => {
          const next = e.relatedTarget as Node | null;
          if (!next || !sidebarEl?.contains(next)) {
            autoHideCtrl?.setKeyboardFocus(false);
          }
        }}
        oncontextmenu={handleSidebarContextMenu}
      >
        {@render drawerContent()}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class={[
            "drawer-resize-edge",
            { active: resizingCol === "drawerWidth" },
          ]}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize drawer"
          aria-valuemin={MIN_DRAWER_WIDTH}
          aria-valuemax={MAX_DRAWER_WIDTH}
          aria-valuenow={drawerWidth}
          tabindex="0"
          onpointerdown={(e) => startResize("drawerWidth", e)}
          ondblclick={() => resetSplitter("drawerWidth")}
          onkeydown={(e) => handleSplitterKeydown("drawerWidth", e)}
        ></div>
      </aside>
    {:else}
      <div
        class={[
          "classic-overlay",
          { shown: drawerOverlayShown, translucent: drawerTranslucent },
        ]}
        aria-label="Sidebar and file list"
        aria-hidden={!drawerOverlayShown}
        inert={!drawerOverlayShown}
        bind:this={sidebarEl}
        onpointerenter={() => autoHideCtrl?.enterDrawer()}
        onpointerleave={() => {
          if (!fileDragState.active) autoHideCtrl?.leaveDrawer();
        }}
        onpointerdown={() => autoHideCtrl?.clearKeyboardFocus()}
        onfocusin={(e) => {
          if (matchesFocusVisible(e.target)) {
            autoHideCtrl?.setKeyboardFocus(true);
          }
        }}
        onfocusout={(e) => {
          const next = e.relatedTarget as Node | null;
          if (!next || !sidebarEl?.contains(next)) {
            autoHideCtrl?.setKeyboardFocus(false);
          }
        }}
      >
        <aside
          class={["col-sidebar", { translucent: sidebarTranslucent }]}
          style:width={`${sidebarWidth}px`}
          aria-label="Sidebar"
          oncontextmenu={handleSidebarContextMenu}
        >
          {@render sidebarContent()}
        </aside>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          class={["divider", { active: resizingCol === "sidebar" }]}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize sidebar"
          aria-valuemin={MIN_SIDEBAR_WIDTH}
          aria-valuemax={MAX_SIDEBAR_WIDTH}
          aria-valuenow={sidebarWidth}
          tabindex="0"
          onpointerdown={(e) => startResize("sidebar", e)}
          ondblclick={() => resetSplitter("sidebar")}
          onkeydown={(e) => handleSplitterKeydown("sidebar", e)}
        ></div>
        {@render fileListPanel(false, false)}
      </div>
    {/if}
  {:else if drawerDockedVisible}
    <aside
      class={[
        "col-drawer",
        "drawer-pinned",
        { translucent: drawerTranslucent },
      ]}
      style:width={`${drawerWidth}px`}
      aria-label="Navigation drawer"
      bind:this={sidebarEl}
      oncontextmenu={handleSidebarContextMenu}
    >
      {@render drawerContent()}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class={[
          "drawer-resize-edge",
          { active: resizingCol === "drawerWidth" },
        ]}
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize drawer"
        aria-valuemin={MIN_DRAWER_WIDTH}
        aria-valuemax={MAX_DRAWER_WIDTH}
        aria-valuenow={drawerWidth}
        tabindex="0"
        onpointerdown={(e) => startResize("drawerWidth", e)}
        ondblclick={() => resetSplitter("drawerWidth")}
        onkeydown={(e) => handleSplitterKeydown("drawerWidth", e)}
      ></div>
    </aside>
  {:else}
    {#if sidebarDockedVisible}
      <aside
        class={["col-sidebar", { translucent: sidebarTranslucent }]}
        style:width={`${sidebarWidth}px`}
        aria-label="Sidebar"
        bind:this={sidebarEl}
        oncontextmenu={handleSidebarContextMenu}
      >
        {@render sidebarContent()}
      </aside>

      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class={["divider", { active: resizingCol === "sidebar" }]}
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize sidebar"
        aria-valuemin={MIN_SIDEBAR_WIDTH}
        aria-valuemax={MAX_SIDEBAR_WIDTH}
        aria-valuenow={sidebarWidth}
        tabindex="0"
        onpointerdown={(e) => startResize("sidebar", e)}
        ondblclick={() => resetSplitter("sidebar")}
        onkeydown={(e) => handleSplitterKeydown("sidebar", e)}
      ></div>
    {/if}

    {#if listDockedVisible}
      {@render fileListPanel(!sidebarDockedVisible, !sidebarDockedVisible)}

      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class={["divider", { active: resizingCol === "list" }]}
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize file list"
        aria-valuemin={MIN_LIST_WIDTH}
        aria-valuemax={MAX_LIST_WIDTH}
        aria-valuenow={listWidth}
        tabindex="0"
        onpointerdown={(e) => startResize("list", e)}
        ondblclick={() => resetSplitter("list")}
        onkeydown={(e) => handleSplitterKeydown("list", e)}
      ></div>
    {/if}
  {/if}

  <main
    class={["col-reader", { translucent: readerTranslucent }]}
    aria-label="Document reader"
  >
    <header
      class={[
        "top-row",
        "reader-top",
        { "traffic-inset": readerNeedsTrafficInset },
      ]}
      data-tauri-drag-region
    >
      <div class="reader-title-group" data-tauri-drag-region>
        {#if readerHasSidebarToggle}
          <button
            type="button"
            class={["icon-btn", { active: drawerOverlayShown }]}
            data-sidebar-toggle
            onclick={toggleSidebarOrDrawer}
            aria-label="Toggle sidebar"
            aria-pressed={drawerOverlayShown}
            title={`Toggle sidebar (${formatShortcut("T")} / ${formatShortcut("\\")})`}
            data-tooltip
          >
            <PanelLeft size={16} strokeWidth={1.75} />
          </button>
        {/if}
        {#if panes.length >= 2}
          <ToolbarToggle
            label="Same width"
            pressed={panesSameWidth}
            onToggle={(next) => (panesSameWidth = next)}
          />
          <div class="toolbar-group" role="group" aria-label="Text size group">
            <div class="text-size-controls" role="group" aria-label="Text size">
              <button
                type="button"
                class="icon-btn text-size-btn"
                onclick={() => setFontSize(displayedFontSize - 1)}
                disabled={displayedFontSize <= MIN_FONT_SIZE}
                aria-label="Decrease text size"
                data-tooltip
              >
                <Minus size={16} strokeWidth={1.75} />
              </button>
              <span class="text-size-value">{displayedFontSize}px</span>
              <button
                type="button"
                class="icon-btn text-size-btn"
                onclick={() => setFontSize(displayedFontSize + 1)}
                disabled={displayedFontSize >= MAX_FONT_SIZE}
                aria-label="Increase text size"
                data-tooltip
              >
                <Plus size={16} strokeWidth={1.75} />
              </button>
            </div>
            <ToolbarToggle
              label="Same text size"
              pressed={sameTextSize}
              onToggle={(next) => setSameTextSize(next)}
            />
          </div>
          <div class="toolbar-session-pill" role="group" aria-label="Open panes">
            <span class="pane-count-pill" data-tauri-drag-region>
              {panes.length} open
            </span>
            <button
              type="button"
              class="toolbar-btn session-close-btn"
              onclick={requestCloseAllPanes}
            >
              Close all
            </button>
          </div>
        {:else if focusedPane}
          <span class="reader-filename" data-tauri-drag-region>
            {formatDisplayFileName(
              focusedPane.fileName,
              focusedPane.relPath,
              focusedPane.projectName,
            )}
          </span>
          {#if focusedPane.projectName && focusedPane.relPath}
            <span class="reader-path" data-tauri-drag-region>
              {focusedPane.projectName} / {focusedPane.relPath}
            </span>
          {/if}
        {/if}
      </div>

      <div class="reader-actions">
        {#if panes.length === 1}
          <div class="text-size-controls" role="group" aria-label="Text size">
            <button
              type="button"
              class="icon-btn text-size-btn"
              onclick={() => setFontSize(displayedFontSize - 1)}
              disabled={displayedFontSize <= MIN_FONT_SIZE}
              aria-label="Decrease text size"
              data-tooltip
            >
              <Minus size={16} strokeWidth={1.75} />
            </button>
            <span class="text-size-value">{displayedFontSize}px</span>
            <button
              type="button"
              class="icon-btn text-size-btn"
              onclick={() => setFontSize(displayedFontSize + 1)}
              disabled={displayedFontSize >= MAX_FONT_SIZE}
              aria-label="Increase text size"
              data-tooltip
            >
              <Plus size={16} strokeWidth={1.75} />
            </button>
          </div>
        {/if}
        {#if panes.length >= 3}
          <button
            type="button"
            class={["icon-btn", { active: taskViewOpen }]}
            onclick={() => setTaskViewOpen(!taskViewOpen)}
            aria-label="Task view"
            aria-pressed={taskViewOpen}
            title="Task view (⇧⌘O)"
            data-tooltip
          >
            <LayoutGrid size={16} strokeWidth={1.75} />
          </button>
        {/if}

        <button
          type="button"
          class="guide-launch-btn"
          onclick={openGuide}
          aria-label="Open Guide"
          data-tooltip
        >
          <span class="guide-launch-box" aria-hidden="true">
            <BookOpen size={14} strokeWidth={1.75} />
          </span>
          <span>Open Guide</span>
        </button>

        <button
          type="button"
          class="icon-btn"
          onclick={() => openPalette("search")}
          aria-label="Search"
          data-tooltip
        >
          <Search size={16} strokeWidth={1.75} />
        </button>

        {#if sidebarHiddenControls}
          <button
            type="button"
            class="icon-btn"
            onclick={openSettingsModal}
            aria-label="Settings"
            data-tooltip
          >
            <Settings size={16} strokeWidth={1.75} />
          </button>
        {/if}

        {#if IS_WINDOWS}
          <WindowControls />
        {/if}
      </div>
    </header>

    {#if globalError}
      <div class="notice-strip" role="alert">
        <span>{globalError}</span>
        <button type="button" class="btn" onclick={() => (globalError = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if paneNotice}
      <div class="notice-strip" role="status">
        <span>{paneNotice}</span>
        <button type="button" class="btn" onclick={() => (paneNotice = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    <div
      class={[
        "reader-strip-wrap",
        {
          hidden: taskViewOpen && !taskViewMorphing,
          morphing: taskViewMorphing,
        },
      ]}
      style:bottom={taskViewMorphing
        ? panes.length >= 2 && showPaneNavigator
          ? "36px"
          : "0px"
        : undefined}
      aria-hidden={taskViewOpen}
      inert={taskViewOpen || taskViewMorphing}
      bind:this={stripHostEl}
    >
      {#if panes.length === 0}
        {#if projects.length === 0}
          <section class="empty-state" aria-label="Welcome">
            <img
              class="welcome-logo"
              src={appIconSrc}
              alt="Unskim"
              width="64"
              height="64"
            />
            <h1 class="empty-title">See what your agents wrote</h1>
            <p class="empty-copy">
              Add a project folder. New and changed Markdown lands in your Inbox.
            </p>
            <button type="button" class="btn" onclick={() => void addFolder()}>
              Add a folder
            </button>
          </section>
        {:else}
          <section class="empty-state" aria-label="No file selected">
            <p class="empty-copy">
              {visibleFiles.length === 0
                ? "Nothing new"
                : "Select a file to read."}
            </p>
          </section>
        {/if}
      {:else}
        <TiledStrip
          bind:this={tiledStripRef}
          items={panes}
          getId={(p) => p.paneId}
          storageKey="document-pane-widths-v1"
          sameWidth={panesSameWidth}
          onSameWidthChange={(next) => {
            panesSameWidth = next;
          }}
          singleFill={true}
          centerPadding={true}
          minWidth={320}
          defaultWidth={440}
          activeId={focusedPaneId}
          onFocusItem={(id) => {
            focusedPaneId = id;
            schedulePersistOpenPanes();
          }}
          minimizedIds={minimizedPaneIds}
          onToggleMinimize={togglePaneMinimize}
          maximizedId={maximizedPaneId}
          onReorder={handleReorderPanes}
          getMinimizedLabel={(p) =>
            formatDisplayFileName(p.fileName, p.relPath, p.projectName)}
          getDragProxyInfo={(p) => ({
            title: formatDisplayFileName(p.fileName, p.relPath, p.projectName),
            subtitle: paneFolderLabel(p),
            lines: extractPlainLines(p, 5),
          })}
          ariaLabel="Open documents"
          translucent={readerTranslucent}
          header={paneCardHeader}
          body={paneCardBody}
          minimizedContent={paneMinimizedContent}
        />
      {/if}
    </div>

    {#if taskViewMounted && panes.length >= 3}
      <div class={["task-view-wrap", { morphing: taskViewMorphing }]}>
        <TaskView
          bind:this={taskViewRef}
          {panes}
          {focusedPaneId}
          {modifiedAtByFileId}
          translucent={readerTranslucent}
          flightControlled={true}
          onOpenPane={jumpToPane}
          onClosePane={requestClosePane}
          onReorder={handleReorderPanes}
          onCloseView={() => setTaskViewOpen(false)}
        />
      </div>
    {/if}

    {#if panes.length >= 2 && showPaneNavigator && (!taskViewOpen || taskViewMorphing)}
      <div
        class={["pane-nav-wrap", { morphing: taskViewMorphing }]}
        bind:this={navWrapEl}
      >
        <PaneNavigator
          {panes}
          {focusedPaneId}
          {visiblePaneIds}
          {minimizedPaneIds}
          translucent={readerTranslucent}
          onSelectPane={jumpToPane}
          onReorder={handleReorderPanes}
          onContextMenu={handlePaneNavigatorContextMenu}
        />
      </div>
    {/if}
    {#if fileDragState.active && fileDragState.overReader}
      <div class="reader-drop-overlay" aria-hidden="true">
        <span class="reader-drop-pill">
          {fileDragState.count > 1
            ? `Drop to open ${fileDragState.count} files in split`
            : "Drop to open"}
        </span>
      </div>
    {/if}
  </main>
</div>

{#if compareOpen}
  <div class="compare-shell">
    <CompareView
      fileName={compareFileName}
      fileMissing={compareHistory?.fileMissing ?? false}
      likelyRenamed={compareHistory?.likelyRenamed ?? false}
      historyHealthy={compareHistory?.historyHealthy ?? historyStatus.healthy}
      historyEnabled={compareHistory?.historyEnabled ?? historyStatus.enabled}
      historyError={compareHistory?.errorMessage ?? historyStatus.errorMessage}
      banner={compareBanner}
      onDismissBanner={() => (compareBanner = null)}
      versions={compareHistory?.versions ?? []}
      payload={comparePayload}
      loading={compareLoading}
      onSelectVersions={(ids) => {
        void selectCompareVersions(ids);
      }}
      onReorderVersions={(ids) => {
        compareSelectedIds = ids;
      }}
      onLoadMore={(versionId, nextOffset) => {
        void loadMoreCompareRows(versionId, nextOffset);
      }}
      onRestore={(versionId, expectedHash) => {
        void handleCompareRestore(versionId, expectedHash, false);
      }}
      onDeleteFileHistory={() => {
        void handleDeleteFileHistory();
      }}
      onClose={closeCompareView}
    />
  </div>
{/if}

{#if pendingDiscard !== null}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) pendingDiscard = null;
    }}
  >
    <div
      class="link-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="unsaved-dialog-title"
    >
      <h2 id="unsaved-dialog-title" class="sheet-title">
        {pendingDiscard.title}
      </h2>
      <p class="dialog-copy">{pendingDiscard.message}</p>
      <div class="dialog-actions">
        <button
          type="button"
          class="btn"
          bind:this={discardCancelBtnEl}
          onclick={() => (pendingDiscard = null)}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn btn-danger"
          onclick={() => {
            const action = pendingDiscard?.onConfirm;
            pendingDiscard = null;
            action?.();
          }}
        >
          {pendingDiscard.confirmLabel}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if pendingRecreateRestore !== null}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) pendingRecreateRestore = null;
    }}
  >
    <div
      class="link-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="recreate-dialog-title"
    >
      <h2 id="recreate-dialog-title" class="sheet-title">
        Recreate deleted file?
      </h2>
      <p class="dialog-copy">
        {compareFileName} no longer exists on disk. Restoring will recreate it from this version.
      </p>
      <div class="dialog-actions">
        <button
          type="button"
          class="btn"
          bind:this={recreateCancelBtnEl}
          onclick={() => (pendingRecreateRestore = null)}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn"
          onclick={() => {
            const target = pendingRecreateRestore;
            pendingRecreateRestore = null;
            if (target) {
              void handleCompareRestore(
                target.versionId,
                target.expectedHash,
                true,
              );
            }
          }}
        >
          Recreate file
        </button>
      </div>
    </div>
  </div>
{/if}

{#if dragActive}
  <div class="drop-overlay" aria-live="polite">
    <div class="drop-box">
      <p class="drop-title">Drop Markdown file to open</p>
    </div>
  </div>
{/if}

{#if paletteOpen}
  <div
    class="modal-backdrop palette-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) closePalette();
    }}
  >
    <div
      class="palette-sheet"
      role="dialog"
      aria-modal="true"
      aria-label="Command palette and search"
    >
      <div class="palette-input-row">
        <Search size={16} strokeWidth={1.75} />
        <input
          type="text"
          class="palette-input"
          placeholder={paletteMode === "files"
            ? "Quick open file… (Enter opens, ⌘Enter beside)"
            : "Search files, contents, or commands…"}
          bind:this={paletteInputEl}
          value={paletteQuery}
          oninput={(e) =>
            schedulePaletteSearch((e.currentTarget as HTMLInputElement).value)}
          onkeydown={handlePaletteKeydown}
        />
      </div>

      <div class="palette-results" role="listbox" aria-label="Search results">
        {#if paletteItems.length === 0}
          <p class="palette-empty">No matching files or commands.</p>
        {:else}
          {#each paletteItems as item, idx (item.id)}
            <button
              type="button"
              role="option"
              aria-selected={idx === paletteIndex}
              class={["palette-item", { selected: idx === paletteIndex }]}
              onclick={() => executePaletteItem(item)}
              onmouseenter={() => (paletteIndex = idx)}
            >
              {#if item.kind === "file"}
                <span class="palette-item-main">
                  <span class="palette-item-title">
                    {item.hit.fileName}
                    <span class="palette-item-path">
                      {item.hit.projectName} / {item.hit.relPath}
                    </span>
                  </span>
                  {#if item.hit.snippet}
                    <span class="palette-item-snippet">{item.hit.snippet}</span>
                  {/if}
                </span>
                {#if item.hit.status === "unread"}
                  <span class="palette-dot" aria-label="Unread"></span>
                {:else if item.hit.status === "changed"}
                  <span class="palette-dot changed" aria-label="Changed"></span>
                {/if}
              {:else}
                <span class="palette-item-title">{item.label}</span>
                {#if item.hint}
                  <span class="palette-item-hint">{item.hint}</span>
                {/if}
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    </div>
  </div>
{/if}

{#if settingsOpen}
  <SettingsModal
    {sidebarStyle}
    {autoHideSidebar}
    {drawerPinned}
    {showPaneNavigator}
    {defaultView}
    restoreOpenPanes={restoreOpenPanesPref}
    {showStatsFooter}
    {confirmCloseMultiple}
    {rowDensity}
    {theme}
    isDark={resolvedIsDark}
    {refreshRateCap}
    {reduceMotionOverride}
    {surface}
    {effectiveSurface}
    {reduceTransparency}
    {translucentArea}
    {surfaceControlsDisabled}
    {blurAvailable}
    {blurRadius}
    minBlurRadius={MIN_BLUR_RADIUS}
    maxBlurRadius={MAX_BLUR_RADIUS}
    {bgOpacity}
    minBgOpacity={MIN_BG_OPACITY}
    maxBgOpacity={MAX_BG_OPACITY}
    {sortBy}
    {docFont}
    {displayedFontSize}
    minFontSize={MIN_FONT_SIZE}
    maxFontSize={MAX_FONT_SIZE}
    {sameTextSize}
    {lineWidth}
    {docLineHeight}
    {paragraphSpacing}
    {codeWordWrap}
    {preferredDiffMode}
    {autoOpenOutline}
    {defaultDiffView}
    {expandFrontMatter}
    {showProvenanceBar}
    {autoRealityCheck}
    {realityCheckSymbols}
    {groupStacks}
    {editorCommand}
    editors={EDITORS}
    {vimMode}
    {editorTabSize}
    {editorWordWrap}
    {editorDefaultPreview}
    {interactiveCheckboxes}
    {projects}
    {hasClaudePlans}
    {claudePlansAdded}
    {importDiscovering}
    {historyStatus}
    {historyBusy}
    {perfOverlayOpen}
    {cliStatus}
    {cliBusy}
    {cliNotice}
    onInstallCli={() => void handleInstallCli()}
    onRefreshCliStatus={() => void refreshCliStatus()}
    onClose={() => (settingsOpen = false)}
    onSetSidebarStyle={setSidebarStyle}
    onSetAutoHideSidebar={setAutoHideSidebar}
    onSetDrawerPinned={setDrawerPinned}
    onSetShowPaneNavigator={setShowPaneNavigator}
    onSetDefaultView={setDefaultView}
    onSetRestoreOpenPanes={(v) => {
      restoreOpenPanesPref = v;
      saveUiPrefs();
    }}
    onSetShowStatsFooter={setShowStatsFooter}
    onSetConfirmCloseMultiple={setConfirmCloseMultiple}
    onSetRowDensity={setRowDensity}
    onSetTheme={setTheme}
    onSetRefreshRateCap={(v) => {
      refreshRateCap = v;
      setTargetMaxHz(v);
      saveUiPrefs();
    }}
    onSetReduceMotionOverride={(v) => {
      reduceMotionOverride = v;
      if (typeof document !== "undefined") {
        document.documentElement.dataset.reduceMotion =
          v === "reduce" ? "true" : "false";
      }
      saveUiPrefs();
    }}
    onSetSurface={setSurface}
    onSetTranslucentArea={setTranslucentArea}
    onSetBlurRadius={setBlurRadius}
    onSetBgOpacity={setBgOpacity}
    onResetAppearance={resetAppearance}
    onSetSortBy={(v) => void setSortBy(v)}
    onSetDocFont={setDocFont}
    onSetFontSize={setFontSize}
    onSetSameTextSize={setSameTextSize}
    onSetLineWidth={setLineWidth}
    onSetDocLineHeight={(v) => {
      docLineHeight = v;
      saveUiPrefs();
    }}
    onSetParagraphSpacing={(v) => {
      paragraphSpacing = v;
      saveUiPrefs();
    }}
    onSetCodeWordWrap={(v) => {
      codeWordWrap = v;
      saveUiPrefs();
    }}
    onSetPreferredDiffMode={(v) => {
      preferredDiffMode = v;
      saveUiPrefs();
    }}
    onSetAutoOpenOutline={setAutoOpenOutline}
    onSetDefaultDiffView={setDefaultDiffView}
    onSetExpandFrontMatter={setExpandFrontMatter}
    onSetShowProvenanceBar={setShowProvenanceBar}
    onSetAutoRealityCheck={setAutoRealityCheck}
    onSetRealityCheckSymbols={setRealityCheckSymbols}
    onSetGroupStacks={setGroupStacks}
    onSetEditor={setEditor}
    onSetVimMode={setVimMode}
    onSetEditorTabSize={(v) => {
      editorTabSize = v;
      saveUiPrefs();
    }}
    onSetEditorWordWrap={(v) => {
      editorWordWrap = v;
      saveUiPrefs();
    }}
    onSetEditorDefaultPreview={setEditorDefaultPreview}
    onSetInteractiveCheckboxes={setInteractiveCheckboxes}
    onAddClaudePlans={() => void addClaudePlans()}
    onImportProjects={() => void importProjectsFromFolder()}
    onAddFolder={() => void addFolder()}
    onToggleMute={(p) => void toggleMute(p)}
    onRemoveProject={(p) => void removeProject(p)}
    onToggleHistoryEnabled={(v) => void toggleHistoryEnabled(v)}
    onDeleteAllHistory={() => void openDeleteAllHistoryConfirm()}
    onTogglePerfOverlay={(v) => (perfOverlayOpen = v)}
    onOpenGuide={() => {
      settingsOpen = false;
      openGuide();
    }}
    onResetLayout={resetLayoutWidths}
    onResetAllUiPrefs={resetAllUiPrefs}
  />
{/if}

{#if tagsModalFile}
  <TagsModal
    fileName={tagsModalFile.fileName}
    initialTags={tagsModalFile.tags}
    {allTags}
    onSave={(tags) => void saveTagsForModal(tags)}
    onClose={() => (tagsModalFile = null)}
  />
{/if}

{#if closeAllModalOpen}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget && !closeAllBusy) {
        closeAllModalOpen = false;
      }
    }}
  >
    <div
      class="link-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="close-all-title"
    >
      {#if dirtyPanesForCloseAll.length > 0}
        <h2 id="close-all-title" class="sheet-title">
          Unsaved changes
        </h2>
        <p class="dialog-copy">
          These files have unsaved text:
        </p>
        <ul class="dirty-list">
          {#each dirtyPanesForCloseAll as p (p.paneId)}
            <li>{formatDisplayFileName(p.fileName, p.relPath, p.projectName)}</li>
          {/each}
        </ul>
        <div class="dialog-actions">
          <button
            type="button"
            class="btn"
            disabled={closeAllBusy}
            onclick={() => (closeAllModalOpen = false)}
          >
            Cancel
          </button>
          <button
            type="button"
            class="btn btn-danger"
            disabled={closeAllBusy}
            onclick={executeCloseAll}
          >
            Discard
          </button>
          <button
            type="button"
            class="btn btn-primary"
            disabled={closeAllBusy}
            onclick={() => void saveAllAndClosePanes()}
          >
            {closeAllBusy ? "Saving…" : "Save all"}
          </button>
        </div>
      {:else}
        <h2 id="close-all-title" class="sheet-title">
          Close all {panes.length} panes?
        </h2>
        <p class="dialog-copy">
          You can undo right afterward from the toast at the bottom.
        </p>
        <div class="dialog-actions">
          <button
            type="button"
            class="btn"
            onclick={() => (closeAllModalOpen = false)}
          >
            Cancel
          </button>
          <button
            type="button"
            class="btn btn-primary"
            onclick={executeCloseAll}
          >
            Close all
          </button>
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if closeAllUndo}
  <div class="undo-toast" role="status" aria-live="polite">
    <span class="undo-toast-text">Closed {closeAllUndo.count} files.</span>
    <button type="button" class="toolbar-btn" onclick={undoCloseAll}>
      Undo
    </button>
  </div>
{/if}

{#if confirmDeleteAllHistory}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) confirmDeleteAllHistory = false;
    }}
  >
    <div
      class="link-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="delete-all-history-title"
    >
      <h2 id="delete-all-history-title" class="sheet-title">
        Delete all version history?
      </h2>
      <p class="dialog-copy">
        This permanently removes every saved version across all folders. Old versions may contain text you later removed, including secrets, so clearing removes those copies too. Your current files on disk are not touched.
      </p>
      <div class="dialog-actions">
        <button
          type="button"
          class="btn"
          bind:this={deleteAllCancelBtnEl}
          onclick={() => (confirmDeleteAllHistory = false)}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn btn-danger"
          disabled={historyBusy}
          onclick={() => void confirmAndDeleteAllHistory()}
        >
          Delete all history
        </button>
      </div>
    </div>
  </div>
{/if}

{#if pendingUrl !== null}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) closeLinkModal();
    }}
  >
    <div
      class="link-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="link-dialog-title"
    >
      <h2 id="link-dialog-title" class="sheet-title">Open external link?</h2>
      <p class="dialog-copy">
        This link opens in your default browser outside this app:
      </p>
      {#if pendingUrlHost}
        <p class="dialog-host-line">
          Host: <strong class="dialog-host">{pendingUrlHost}</strong>
        </p>
      {/if}
      {#if pendingUrlHasUserinfo}
        <p class="dialog-error" role="alert">
          Warning: this URL contains credentials or text before @. Check the host above carefully.
        </p>
      {/if}
      <code class="dialog-url">{pendingUrl}</code>
      {#if linkError}
        <p class="dialog-error" role="alert">{linkError}</p>
      {/if}
      <div class="dialog-actions">
        <button
          type="button"
          class="btn"
          bind:this={cancelBtnEl}
          onclick={closeLinkModal}
        >
          Cancel
        </button>
        <button type="button" class="btn" onclick={() => void confirmOpenLink()}>
          Open link
        </button>
      </div>
    </div>
  </div>
{/if}

{#if importDiscovery}
  <ImportFoldersModal
    discovery={importDiscovery}
    busy={importConfirmBusy}
    onConfirm={(batchId, ids) => void confirmImportDiscovery(batchId, ids)}
    onCancel={cancelImportDiscovery}
  />
{/if}

{#if importProgress}
  <ImportProgressToast
    progress={importProgress}
    onCancel={cancelFolderImport}
    onRetry={() => void retryFailedImports()}
    onDismiss={() => (importProgress = null)}
  />
{/if}

{#if guideOpen}
  <Guide
    themeMode={theme}
    {demoState}
    {demoBusy}
    onClose={closeGuide}
    onTryDemo={() => void runTryDemo()}
    onRemoveDemo={() => void runRemoveDemo()}
  />
{/if}

<Tooltip />
{#if focusMode}
  <button
    type="button"
    class="icon-btn focus-exit-btn"
    aria-label="Exit focus mode"
    title="Exit focus mode (Esc)"
    data-tooltip
    onclick={() => (focusMode = false)}
  >
    <X size={16} strokeWidth={1.75} />
  </button>
{/if}
<PerfOverlay visible={perfOverlayOpen} maxHz={refreshRateCap} />

<style>
  :root,
  :global(html[data-theme="light"]) {
    --reader: #ffffff;
    --list: #fafafa;
    --sidebar: #f2f2f3;
    --line: #e3e3e5;
    --selected: #e6e6e9;
    --text: #1d1d1f;
    --muted: #5f5f66;
    --accent: #0a5fd1;
    --diff-add: #e3f4e5;
    --diff-del: #fbe5e5;
    --diff-add-word: #b9e4be;
    --diff-del-word: #f4bebe;
    --window-hairline: rgba(0, 0, 0, 0.08);
    --ui-font: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    --mono-font: ui-monospace, Menlo, "Cascadia Mono", Consolas, monospace;
    --motion-duration: 200ms;
    --motion-ease: cubic-bezier(0.2, 0, 0, 1);
    color-scheme: light;
  }

  :global(html[data-theme="dark"]) {
    --reader: #1e1e20;
    --list: #232326;
    --sidebar: #28282b;
    --line: #38383c;
    --selected: #3a3a40;
    --text: #ececee;
    --muted: #a8a8b0;
    --accent: #7ab0ff;
    --diff-add: #1f3a27;
    --diff-del: #44262a;
    --diff-add-word: #2e603c;
    --diff-del-word: #6e333a;
    --window-hairline: rgba(255, 255, 255, 0.14);
    color-scheme: dark;
  }

  :global(html[data-theme="paper"]) {
    --reader: #faf8f5;
    --list: #f3f0eb;
    --sidebar: #ece8e1;
    --line: #dcd6cb;
    --selected: #e5dfd4;
    --text: #1f1d1b;
    --muted: #615b53;
    --accent: #1d5a96;
    --diff-add: #e2f1e4;
    --diff-del: #f7dfd9;
    --diff-add-word: #c0e2c5;
    --diff-del-word: #eab9ae;
    --window-hairline: rgba(31, 29, 27, 0.1);
    color-scheme: light;
  }

  :global(html[data-theme="solarized-light"]) {
    --reader: #fdf6e3;
    --list: #f5eedb;
    --sidebar: #eee8d5;
    --line: #d8d1bd;
    --selected: #e6dfc8;
    --text: #3b4b52;
    --muted: #657b83;
    --accent: #268bd2;
    --diff-add: #e5edd3;
    --diff-del: #f5ded4;
    --diff-add-word: #cbdba8;
    --diff-del-word: #eabca7;
    --window-hairline: rgba(59, 75, 82, 0.12);
    color-scheme: light;
  }

  :global(html[data-theme="sage"]) {
    --reader: #f4f7f4;
    --list: #ecf1ec;
    --sidebar: #e4eae4;
    --line: #cfdad0;
    --selected: #dce5dc;
    --text: #1d261f;
    --muted: #526155;
    --accent: #2e6f4e;
    --diff-add: #dcefe0;
    --diff-del: #f4dfdc;
    --diff-add-word: #b5dfc0;
    --diff-del-word: #e9bab3;
    --window-hairline: rgba(29, 38, 31, 0.1);
    color-scheme: light;
  }

  :global(html[data-theme="sepia"]) {
    --reader: #f7f1e3;
    --list: #efe7d6;
    --sidebar: #e6dcc8;
    --line: #d4c8b0;
    --selected: #ddd2bc;
    --text: #3b2f1e;
    --muted: #6e5f4b;
    --accent: #8c4a12;
    --diff-add: #dfe9d3;
    --diff-del: #f0d7d1;
    --diff-add-word: #c5dba9;
    --diff-del-word: #e5b3a7;
    --window-hairline: rgba(59, 47, 30, 0.12);
    color-scheme: light;
  }

  :global(html[data-theme="nord"]) {
    --reader: #2e3440;
    --list: #292e39;
    --sidebar: #242933;
    --line: #3b4252;
    --selected: #434c5e;
    --text: #e5e9f0;
    --muted: #aeb6c4;
    --accent: #88c0d0;
    --diff-add: #283f37;
    --diff-del: #4a2d34;
    --diff-add-word: #365c4f;
    --diff-del-word: #6e3d49;
    --window-hairline: rgba(229, 233, 240, 0.14);
    color-scheme: dark;
  }

  :global(html[data-theme="dracula"]) {
    --reader: #21222c;
    --list: #1d1e26;
    --sidebar: #191a21;
    --line: #343746;
    --selected: #383b4d;
    --text: #f1f2f6;
    --muted: #a6aac4;
    --accent: #a78bfa;
    --diff-add: #1f3b2e;
    --diff-del: #482732;
    --diff-add-word: #2f5e48;
    --diff-del-word: #71374a;
    --window-hairline: rgba(241, 242, 246, 0.14);
    color-scheme: dark;
  }

  :global(html[data-theme="gruvbox-dark"]) {
    --reader: #282828;
    --list: #232323;
    --sidebar: #1d2021;
    --line: #3c3836;
    --selected: #45403d;
    --text: #ebdbb2;
    --muted: #bdae93;
    --accent: #d79921;
    --diff-add: #323c26;
    --diff-del: #4a2623;
    --diff-add-word: #475734;
    --diff-del-word: #73342f;
    --window-hairline: rgba(235, 219, 178, 0.14);
    color-scheme: dark;
  }

  :global(html[data-reduce-motion="true"]) {
    --motion-duration: 0ms;
  }

  :global(html[data-theme="high-contrast"]) {
    --reader: #000000;
    --list: #0a0a0a;
    --sidebar: #111111;
    --line: #6e6e73;
    --selected: #26262a;
    --text: #ffffff;
    --muted: #e5e5ea;
    --accent: #66b3ff;
    --diff-add: #0f3d1e;
    --diff-del: #4a1219;
    --diff-add-word: #1b6b35;
    --diff-del-word: #82202c;
    --window-hairline: rgba(255, 255, 255, 0.35);
    color-scheme: dark;
  }

  @media (prefers-color-scheme: dark) {
    :global(html[data-theme="system"]) {
      --reader: #1e1e20;
      --list: #232326;
      --sidebar: #28282b;
      --line: #38383c;
      --selected: #3a3a40;
      --text: #ececee;
      --muted: #a8a8b0;
      --accent: #7ab0ff;
      --diff-add: #1f3a27;
      --diff-del: #44262a;
      --diff-add-word: #2e603c;
      --diff-del-word: #6e333a;
      --window-hairline: rgba(255, 255, 255, 0.14);
      color-scheme: dark;
    }
  }

  :global(*),
  :global(*::before),
  :global(*::after) {
    box-sizing: border-box;
  }

  :global(html),
  :global(body) {
    margin: 0;
    padding: 0;
    height: 100%;
    overflow: hidden;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.4;
    -webkit-font-smoothing: antialiased;
  }

  :global(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    :global(*),
    :global(*::before),
    :global(*::after) {
      transition: none !important;
      animation: none !important;
    }
  }

  .workspace {
    height: 100vh;
    width: 100vw;
    display: flex;
    overflow: hidden;
  }

  .workspace.hidden {
    display: none;
  }

  .workspace.focus-mode :global(.col-sidebar),
  .workspace.focus-mode :global(.col-list),
  .workspace.focus-mode :global(.col-drawer),
  .workspace.focus-mode :global(.sidebar-edge-trigger),
  .workspace.focus-mode :global(.col-resizer),
  .workspace.focus-mode :global(.reader-top),
  .workspace.focus-mode :global(.pane-nav-wrap),
  .workspace.focus-mode :global(.pane-toolbar) {
    display: none;
  }

  .focus-exit-btn {
    position: fixed;
    top: 12px;
    right: 12px;
    z-index: 95;
    border: 1px solid var(--line);
    background: var(--reader);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.16);
  }

  @media print {
    :global(body),
    :global(html),
    .workspace,
    .col-reader,
    .reader-strip-wrap,
    :global(.cards-stage),
    :global(.cards-row),
    :global(.card-slot) {
      background: #ffffff !important;
      color: #111111 !important;
      display: block !important;
      position: static !important;
      width: 100% !important;
      height: auto !important;
      overflow: visible !important;
      padding: 0 !important;
      margin: 0 !important;
      border: 0 !important;
    }

    :global(.col-sidebar),
    :global(.col-list),
    :global(.col-drawer),
    :global(.sidebar-edge-trigger),
    :global(.col-resizer),
    :global(.reader-top),
    :global(.pane-nav-wrap),
    :global(.task-view-wrap),
    :global(.resize-handle),
    .focus-exit-btn,
    .notice-strip,
    .modal-backdrop,
    :global(.compare-shell),
    :global(.perf-overlay),
    :global(.card-minimized) {
      display: none !important;
    }
  }

  .workspace.resizing {
    cursor: col-resize;
    user-select: none;
  }

  .workspace.resizing-row {
    cursor: row-resize;
    user-select: none;
  }

  .workspace::after,
  .compare-shell::after {
    content: "";
    position: fixed;
    inset: 0;
    pointer-events: none;
    z-index: 70;
    border-radius: var(--window-corner-radius, 0px);
    box-shadow: inset 0 0 0 0.5px var(--window-hairline);
  }

  .compare-shell {
    height: 100vh;
    width: 100vw;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--reader);
  }

  /* Auto-hide sidebar hover trigger & overlay */
  .sidebar-edge-trigger {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: 16px;
    z-index: 55;
  }

  .col-drawer {
    position: relative;
    width: 290px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--sidebar);
    border-right: 1px solid var(--line);
  }

  .col-drawer.translucent {
    background: color-mix(in srgb, var(--sidebar) var(--bg-alpha, 80%), transparent);
  }

  .col-drawer.drawer-overlay {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    z-index: 58;
    transform: translateX(-100%);
    opacity: 0;
    pointer-events: none;
    transition:
      transform var(--motion-duration) var(--motion-ease),
      opacity var(--motion-duration) var(--motion-ease);
    box-shadow: 4px 0 18px rgba(0, 0, 0, 0.14);
  }

  .col-drawer.drawer-overlay.translucent {
    backdrop-filter: blur(24px);
    -webkit-backdrop-filter: blur(24px);
    background: color-mix(in srgb, var(--sidebar) 94%, transparent);
  }

  .col-drawer.drawer-overlay.shown {
    transform: translateX(0);
    opacity: 1;
    pointer-events: auto;
  }

  .classic-overlay {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    z-index: 58;
    display: flex;
    background: var(--sidebar);
    border-right: 1px solid var(--line);
    transform: translateX(-100%);
    opacity: 0;
    pointer-events: none;
    transition:
      transform var(--motion-duration) var(--motion-ease),
      opacity var(--motion-duration) var(--motion-ease);
    box-shadow: 4px 0 18px rgba(0, 0, 0, 0.14);
  }

  .classic-overlay.translucent {
    backdrop-filter: blur(24px);
    -webkit-backdrop-filter: blur(24px);
    background: color-mix(in srgb, var(--sidebar) 94%, transparent);
  }

  .classic-overlay.shown {
    transform: translateX(0);
    opacity: 1;
    pointer-events: auto;
  }

  .drawer-top {
    padding-left: 84px;
    justify-content: flex-end;
  }

  .drawer-top.win-left-align,
  .sidebar-top.win-left-align {
    padding-left: 12px;
    justify-content: flex-start;
  }

  :global(*::-webkit-scrollbar) {
    width: 8px;
    height: 8px;
  }

  :global(*::-webkit-scrollbar-track) {
    background: transparent;
  }

  :global(*::-webkit-scrollbar-thumb) {
    background: color-mix(in srgb, var(--muted) 32%, transparent);
    border-radius: 6px;
    border: 2px solid transparent;
    background-clip: content-box;
  }

  :global(*::-webkit-scrollbar-thumb:hover) {
    background: color-mix(in srgb, var(--muted) 52%, transparent);
    background-clip: content-box;
  }

  .drawer-top-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .drawer-switcher {
    flex-shrink: 0;
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .drawer-files {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .drawer-files-header {
    height: 36px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
  }

  .drawer-files-title {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .col-sidebar {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--sidebar);
  }

  .col-sidebar.translucent {
    background: color-mix(in srgb, var(--sidebar) var(--bg-alpha, 80%), transparent);
  }

  .col-list {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--list);
  }

  .col-list.translucent {
    background: color-mix(in srgb, var(--list) var(--bg-alpha, 80%), transparent);
  }

  .col-reader {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
  }

  .col-reader.translucent {
    background: color-mix(in srgb, var(--reader) var(--bg-alpha, 80%), transparent);
  }

  .divider-h {
    height: 1px;
    flex-shrink: 0;
    background: var(--line);
    position: relative;
    cursor: row-resize;
    z-index: 5;
  }

  .divider-h::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: -4px;
    bottom: -4px;
  }

  .divider-h::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 28px;
    height: 3px;
    border-radius: 2px;
    transform: translate(-50%, -50%);
    background: var(--muted);
    opacity: 0;
    transition: opacity 150ms ease;
    pointer-events: none;
  }

  .divider-h:hover::after,
  .divider-h:focus-visible::after,
  .divider-h.active::after {
    opacity: 1;
  }

  .divider-h:hover,
  .divider-h:focus-visible,
  .divider-h.active {
    background: var(--accent);
  }

  .divider-h.active::after {
    background: var(--accent);
  }

  .drawer-resize-edge {
    position: absolute;
    top: 0;
    bottom: 0;
    right: -4px;
    width: 8px;
    cursor: col-resize;
    z-index: 10;
  }

  .drawer-resize-edge::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 2px;
    transform: translateX(-50%);
    background: transparent;
  }

  .drawer-resize-edge::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 3px;
    height: 28px;
    border-radius: 2px;
    transform: translate(-50%, -50%);
    background: var(--muted);
    opacity: 0;
    transition: opacity 150ms ease;
    pointer-events: none;
  }

  .drawer-resize-edge:hover::after,
  .drawer-resize-edge:focus-visible::after,
  .drawer-resize-edge.active::after {
    opacity: 1;
  }

  .drawer-resize-edge:hover::before,
  .drawer-resize-edge:focus-visible::before,
  .drawer-resize-edge.active::before {
    background: var(--accent);
  }

  .drawer-resize-edge.active::after {
    background: var(--accent);
  }

  .divider {
    width: 1px;
    flex-shrink: 0;
    background: var(--line);
    position: relative;
    cursor: col-resize;
    z-index: 5;
  }

  .divider::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: -4px;
    right: -4px;
  }

  .divider::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 3px;
    height: 28px;
    border-radius: 2px;
    transform: translate(-50%, -50%);
    background: var(--muted);
    opacity: 0;
    transition: opacity 150ms ease;
    pointer-events: none;
  }

  .divider:hover::after,
  .divider:focus-visible::after,
  .divider.active::after {
    opacity: 1;
  }

  .divider:hover,
  .divider:focus-visible,
  .divider.active {
    background: var(--accent);
  }

  .divider.active::after {
    background: var(--accent);
  }

  .top-row {
    height: 52px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line);
  }

  .sidebar-top {
    padding-left: 80px;
    justify-content: flex-end;
  }

  .list-top.traffic-inset {
    padding-left: 84px;
  }

  .top-title {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .top-count {
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .filter-strip {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
    flex-shrink: 0;
    scrollbar-width: none;
  }

  .filter-strip::-webkit-scrollbar {
    display: none;
  }

  .filter-pill {
    appearance: none;
    height: 22px;
    padding: 0 7px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
  }

  .filter-pill:hover {
    color: var(--text);
    background: var(--selected);
  }

  .filter-pill.active {
    color: var(--text);
    background: var(--selected);
    border-color: var(--line);
  }

  .reader-top {
    justify-content: space-between;
    padding: 0 16px;
  }

  .reader-top.traffic-inset {
    padding-left: 84px;
  }

  .reader-title-group {
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
    flex: 1;
  }

  .toolbar-group {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .reader-filename {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .reader-path {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .text-size-controls {
    display: inline-flex;
    align-items: center;
    gap: 0;
    height: 28px;
    padding: 0;
    border-radius: 6px;
    border: 1px solid var(--line);
    background: transparent;
    overflow: hidden;
    flex-shrink: 0;
  }

  .text-size-btn {
    width: 28px;
    height: 28px;
    border-radius: 0;
  }

  .text-size-value {
    min-width: 40px;
    text-align: center;
    font-family: var(--mono-font);
    font-size: 13px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    user-select: none;
  }

  .toolbar-session-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px;
    margin-left: 4px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--line) 90%, var(--muted) 25%);
    background: color-mix(in srgb, var(--selected) 48%, var(--sidebar));
    flex-shrink: 0;
  }

  .pane-count-pill {
    height: 24px;
    padding: 0 9px;
    border-radius: 4px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
  }

  .toolbar-btn.session-close-btn {
    height: 24px;
    padding: 0 9px;
    border-radius: 4px;
    background: var(--list);
    font-size: 12px;
  }

  .toolbar-btn.session-close-btn:hover {
    background: var(--selected);
  }

  .reader-drop-overlay {
    position: absolute;
    inset: 60px 10px 10px 10px;
    z-index: 60;
    pointer-events: none;
    border-radius: 8px;
    border: 2px dashed var(--accent);
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 20px;
  }

  .reader-drop-pill {
    padding: 8px 14px;
    border-radius: 6px;
    border: 1px solid var(--accent);
    background: var(--sidebar);
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    box-shadow: 0 10px 24px rgba(0, 0, 0, 0.25);
  }

  .toolbar-btn {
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
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
  }

  .toolbar-btn:hover {
    background: var(--selected);
  }

  .toolbar-btn:active {
    opacity: 0.72;
  }

  .dirty-list {
    margin: 0;
    padding-left: 18px;
    font-size: 13px;
    color: var(--text);
    max-height: 180px;
    overflow-y: auto;
  }

  .undo-toast {
    position: fixed;
    left: 50%;
    bottom: 20px;
    transform: translateX(-50%);
    z-index: 95;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--list);
    color: var(--text);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.22);
    font-size: 13px;
  }

  .undo-toast-text {
    white-space: nowrap;
  }

  .reader-actions {
    display: flex;
    align-items: center;
    align-self: stretch;
    gap: 8px;
    flex-shrink: 0;
  }

  .guide-launch-btn {
    appearance: none;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    height: 28px;
    padding: 0 10px 0 4px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .guide-launch-btn:hover {
    background: var(--selected);
  }

  .guide-launch-btn:active {
    opacity: 0.72;
  }

  .guide-launch-box {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: var(--accent);
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .sidebar-nav {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
    padding: 12px 8px 4px;
  }

  .projects-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .project-row-wrap {
    display: flex;
  }

  .sidebar-row {
    appearance: none;
    width: 100%;
    height: 28px;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 0 8px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    cursor: pointer;
    text-align: left;
  }

  .sidebar-row:hover {
    background: var(--selected);
  }

  .sidebar-row.selected {
    background: var(--selected);
    font-weight: 500;
  }

  .sidebar-row.muted {
    color: var(--muted);
  }

  .sidebar-row-label {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .truncate {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-count {
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .sidebar-footer {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px;
    border-top: 1px solid var(--line);
    flex-shrink: 0;
  }

  .footer-add {
    flex: 1;
  }

  .icon-btn {
    appearance: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .icon-btn:active:not(:disabled) {
    opacity: 0.72;
  }

  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .btn {
    appearance: none;
    border: 1px solid var(--line);
    background: var(--sidebar);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    padding: 4px 12px;
    border-radius: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .btn-danger:not(:disabled) {
    background: var(--diff-del);
    color: var(--text);
  }

  .notice-strip {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    font-size: 13px;
  }

  .list-empty {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .muted-text {
    color: var(--muted);
    font-size: 12px;
    margin: 0;
  }

  .reader-strip-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .reader-strip-wrap.hidden {
    visibility: hidden;
    pointer-events: none;
    position: absolute;
    top: 52px;
    left: 0;
    right: 0;
    bottom: 0;
    opacity: 0;
  }

  .reader-strip-wrap.morphing {
    position: absolute;
    top: 52px;
    left: 0;
    right: 0;
    z-index: 3;
    overflow: visible;
    pointer-events: none;
    visibility: visible;
    opacity: 1;
  }

  .task-view-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    position: relative;
    z-index: 2;
  }

  .task-view-wrap.morphing {
    position: absolute;
    top: 52px;
    left: 0;
    right: 0;
    bottom: 0;
    pointer-events: none;
  }

  .pane-nav-wrap {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
  }

  .pane-nav-wrap.morphing {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 4;
  }

  .minimized-label {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    font-size: 12px;
    font-weight: 600;
  }

  .welcome-logo {
    width: 64px;
    height: 64px;
    display: block;
    margin-bottom: 4px;
  }

  .empty-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 32px;
    text-align: center;
  }

  .empty-title {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
  }

  .empty-copy {
    margin: 0;
    color: var(--muted);
    max-width: 38ch;
  }

  /* Drag overlay */
  .drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    align-items: center;
    justify-content: center;
    background: color-mix(in srgb, var(--reader) 85%, transparent);
    pointer-events: none;
  }

  .drop-box {
    padding: 24px 32px;
    border: 1px dashed var(--line);
    border-radius: 10px;
    background: var(--reader);
  }

  .drop-title {
    margin: 0;
    font-size: 14px;
    font-weight: 500;
  }

  /* Modals */
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: rgba(0, 0, 0, 0.28);
  }

  .palette-backdrop {
    align-items: flex-start;
    padding-top: 96px;
  }

  .palette-sheet {
    width: 100%;
    max-width: 540px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .palette-input-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
  }

  .palette-input {
    flex: 1;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 14px;
  }

  .palette-results {
    max-height: 360px;
    overflow-y: auto;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .palette-empty {
    margin: 12px 8px;
    color: var(--muted);
    font-size: 13px;
  }

  .palette-item {
    appearance: none;
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--text);
    padding: 8px 12px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
    cursor: pointer;
    font-family: var(--ui-font);
    font-size: 13px;
  }

  .palette-item.selected {
    background: var(--selected);
  }

  .palette-item-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .palette-item-title {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-weight: 500;
  }

  .palette-item-path,
  .palette-item-snippet,
  .palette-item-hint {
    font-size: 11px;
    color: var(--muted);
  }

  .palette-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    flex-shrink: 0;
  }

  .palette-dot.changed {
    background: transparent;
    border: 1.5px solid var(--accent);
  }

  .sheet-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .link-dialog {
    width: 100%;
    max-width: 480px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .dialog-copy,
  .dialog-host-line {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }

  .dialog-host {
    color: var(--text);
    font-family: var(--mono-font);
    font-weight: 600;
  }

  .dialog-url {
    display: block;
    padding: 8px 12px;
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    font-family: var(--mono-font);
    font-size: 12px;
    line-height: 1.5;
    word-break: break-all;
    user-select: all;
  }

  .dialog-error {
    margin: 0;
    font-size: 12px;
    padding: 8px 12px;
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
