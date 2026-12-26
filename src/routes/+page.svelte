<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import ALargeSmall from "@lucide/svelte/icons/a-large-small";
  import Bell from "@lucide/svelte/icons/bell";
  import BellOff from "@lucide/svelte/icons/bell-off";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import Check from "@lucide/svelte/icons/check";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Copy from "@lucide/svelte/icons/copy";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import Files from "@lucide/svelte/icons/files";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import History from "@lucide/svelte/icons/history";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Mail from "@lucide/svelte/icons/mail";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import MessageSquarePlus from "@lucide/svelte/icons/message-square-plus";
  import Minus from "@lucide/svelte/icons/minus";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Search from "@lucide/svelte/icons/search";
  import Settings from "@lucide/svelte/icons/settings";
  import SquarePen from "@lucide/svelte/icons/square-pen";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import CompareView from "$lib/CompareView.svelte";
  import EditorPane from "$lib/EditorPane.svelte";
  import Guide from "$lib/Guide.svelte";
  import Tooltip from "$lib/Tooltip.svelte";
  import VirtualList from "$lib/VirtualList.svelte";
  import type {
    AppearanceCapabilities,
    AppSettings,
    CommentRow,
    ComparePayload,
    CopiedFeedback,
    DemoState,
    DocumentDiff,
    EditableSource,
    ExternalUrlInfo,
    FileEventPayload,
    FileHistoryPayload,
    FileRow,
    HistoryStatus,
    IndexedOpenResult,
    IndexedReloadResult,
    LastFileMeta,
    PendingStartup,
    ProjectSummary,
    ReloadResult,
    RenderedDocument,
    RestoreResult,
    SaveFileResponse,
    SearchHit,
    SplitDiffRow,
  } from "$lib/types";

  type ViewMode = "inbox" | "all" | number;
  type ThemePref = "system" | "light" | "dark";
  type SurfaceMode = "solid" | "translucent";
  type TranslucentArea = "full" | "sidebars" | "document";
  type DocFont = "serif" | "sans";
  type LineWidth = 60 | 72 | 84;

  const MIN_BLUR_RADIUS = 1;
  const MAX_BLUR_RADIUS = 64;
  const DEFAULT_BLUR_RADIUS = 20;
  const MIN_BG_OPACITY = 55;
  const MAX_BG_OPACITY = 100;
  const DEFAULT_BG_OPACITY = 80;

  const MIN_FONT_SIZE = 13;
  const MAX_FONT_SIZE = 24;
  const DEFAULT_FONT_SIZE = 17;
  const MIN_SIDEBAR_WIDTH = 160;
  const MAX_SIDEBAR_WIDTH = 280;
  const DEFAULT_SIDEBAR_WIDTH = 200;
  const MIN_LIST_WIDTH = 240;
  const MAX_LIST_WIDTH = 400;
  const DEFAULT_LIST_WIDTH = 280;
  const NARROW_BREAKPOINT = 900;
  const UI_PREFS_KEY = "ui-prefs-v1";
  const GUIDE_SEEN_KEY = "guide-seen-v1";
  const SAFE_DATA_URI = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/;
  const ALLOWED_LINK_SCHEME = /^(https?:\/\/|mailto:)/i;
  const MAX_TOTAL_IMAGE_BYTES = 20 * 1024 * 1024;
  const DIFF_CONTEXT_LINES = 2;
  const DIFF_COLLAPSE_MIN_RUN = 6;
  const READER_SPLIT_BREAKPOINT = 800;
  const MAX_PLAIN_TEXT_PREVIEW = 262_144;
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
  let allFiles = $state<FileRow[]>([]);
  let projectFiles = $state<FileRow[]>([]);
  let viewMode = $state<ViewMode>("inbox");
  let selectedIndex = $state(0);

  let doc = $state<RenderedDocument | null>(null);
  let activeIndexedFileId = $state<number | null>(null);
  let activeFileMeta = $state<{ projectName: string; relPath: string } | null>(
    null,
  );
  let activeDiff = $state<DocumentDiff | null>(null);
  let showDiff = $state(false);
  let activeHunk = $state(0);

  // Comments state (Phase 7)
  let comments = $state<CommentRow[]>([]);
  let showComments = $state(false);
  let commentDraft = $state<{
    quote: string;
    lineStart: number | null;
    lineEnd: number | null;
    body: string;
  } | null>(null);
  let selectedDiffRange = $state<{ startIdx: number; endIdx: number } | null>(
    null,
  );
  let copiedFeedback = $state(false);
  let commentTextareaEl = $state<HTMLTextAreaElement | null>(null);
  let commentsSectionEl = $state<HTMLElement | null>(null);
  let errorMsg = $state<string | null>(null);
  let fileMissing = $state(false);
  let loading = $state(false);
  let dragActive = $state(false);
  let hasClaudePlans = $state(false);

  // Persisted UI preferences
  let sidebarWidth = $state(DEFAULT_SIDEBAR_WIDTH);
  let listWidth = $state(DEFAULT_LIST_WIDTH);
  let sidebarOpen = $state(true);
  let isNarrow = $state(false);
  let theme = $state<ThemePref>("system");
  let surface = $state<SurfaceMode>("solid");
  let translucentArea = $state<TranslucentArea>("sidebars");
  let blurRadius = $state(DEFAULT_BLUR_RADIUS);
  let bgOpacity = $state(DEFAULT_BG_OPACITY);
  let blurAvailable = $state(true);
  let reduceTransparency = $state(false);
  let docFont = $state<DocFont>("serif");
  let lineWidth = $state<LineWidth>(72);
  let fontSize = $state(DEFAULT_FONT_SIZE);
  let editorCommand = $state("default");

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

  let settingsOpen = $state(false);
  let guideOpen = $state(false);
  let demoState = $state<DemoState>({
    exists: false,
    edited: false,
    projectId: null,
    fileId: null,
  });
  let demoBusy = $state(false);
  let textPopoverOpen = $state(false);
  let paletteOpen = $state(false);
  let paletteQuery = $state("");
  let paletteHits = $state<SearchHit[]>([]);
  let paletteIndex = $state(0);
  let paletteInputEl = $state<HTMLInputElement | null>(null);
  let paletteSeq = 0;
  let paletteTimer: ReturnType<typeof setTimeout> | null = null;

  let findOpen = $state(false);
  let findQuery = $state("");
  let findInputEl = $state<HTMLInputElement | null>(null);
  let resizingCol = $state<"sidebar" | "list" | null>(null);

  let pendingUrl = $state<string | null>(null);
  let pendingUrlHost = $state<string | null>(null);
  let pendingUrlHasUserinfo = $state(false);
  let linkError = $state<string | null>(null);
  let lastFocusedLink: HTMLAnchorElement | null = null;
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);
  let docArticleEl = $state<HTMLElement | null>(null);
  let readerPaneEl = $state<HTMLElement | null>(null);

  let expandedDiffRuns = $state<number[]>([]);
  let readerWidth = $state(900);
  let showFullPlainText = $state(false);
  let docRenderKey = $state(0);

  // Built-in editor state
  let editMode = $state(false);
  let editorFileId = $state<number | null>(null);
  let editorFileName = $state("");
  let editorSource = $state<EditableSource | null>(null);
  let editorCurrentText = $state("");
  let editorDirty = $state(false);
  let editorSaving = $state(false);
  let editorConflict = $state<{ diskHash: string; diskContent: string | null } | null>(
    null,
  );
  let editorSaveError = $state<string | null>(null);
  let editorNotice = $state<string | null>(null);
  let editorShowPreview = $state(true);
  let editorPreviewDoc = $state<RenderedDocument | null>(null);
  let editorWrapperEl = $state<HTMLDivElement | null>(null);
  let pendingDiscardAction = $state<(() => void) | null>(null);
  let discardCancelBtnEl = $state<HTMLButtonElement | null>(null);
  let editorPreviewSeq = 0;
  let editorPreviewTimer: ReturnType<typeof setTimeout> | null = null;
  let editorSavedSinceOpen = false;

  // Version history & compare view state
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

  let renderToken = 0;
  let openSeq = 0;
  let commentsSeq = 0;
  let listSeq = 0;
  let diffSeq = 0;
  let refreshTimer: ReturnType<typeof setTimeout> | null = null;
  let fontSaveTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  let visibleFiles = $derived(
    viewMode === "inbox"
      ? inboxFiles
      : viewMode === "all"
        ? allFiles
        : projectFiles,
  );
  let totalInboxCount = $derived(inboxFiles.length);
  let claudePlansAdded = $derived(
    projects.some((p) => p.name.toLowerCase() === "plans"),
  );
  let activeProject = $derived(
    typeof viewMode === "number"
      ? (projects.find((p) => p.id === viewMode) ?? null)
      : null,
  );
  let openCommentCount = $derived(
    comments.filter((c) => c.status !== "resolved").length,
  );
  let listHeaderTitle = $derived(
    viewMode === "inbox"
      ? "Inbox"
      : viewMode === "all"
        ? "All files"
        : (activeProject?.name ?? "Files"),
  );
  let readerPathText = $derived(
    activeFileMeta
      ? `${activeFileMeta.projectName} / ${activeFileMeta.relPath}`
      : "",
  );
  let docFontStack = $derived(
    docFont === "serif"
      ? "Charter, ui-serif, Georgia, serif"
      : '-apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif',
  );
  let readerSplitMode = $derived(readerWidth >= READER_SPLIT_BREAKPOINT);

  type DisplayDiffItem<T> =
    | { kind: "row"; row: T; idx: number }
    | { kind: "collapsed"; runId: number; count: number };

  function buildCollapsibleItems<T extends { hunkIndex: number | null }>(
    rows: T[],
    expandedRuns: number[],
  ): DisplayDiffItem<T>[] {
    const out: DisplayDiffItem<T>[] = [];
    const expanded = new Set(expandedRuns);
    let i = 0;
    while (i < rows.length) {
      if (rows[i].hunkIndex !== null) {
        out.push({ kind: "row", row: rows[i], idx: i });
        i++;
        continue;
      }
      const start = i;
      while (i < rows.length && rows[i].hunkIndex === null) i++;
      const end = i; // exclusive
      const runLen = end - start;
      const keepLeading = start === 0 ? 0 : DIFF_CONTEXT_LINES;
      const keepTrailing = end === rows.length ? 0 : DIFF_CONTEXT_LINES;
      const collapsibleCount = runLen - keepLeading - keepTrailing;

      if (collapsibleCount < DIFF_COLLAPSE_MIN_RUN || expanded.has(start)) {
        for (let k = start; k < end; k++) {
          out.push({ kind: "row", row: rows[k], idx: k });
        }
      } else {
        for (let k = start; k < start + keepLeading; k++) {
          out.push({ kind: "row", row: rows[k], idx: k });
        }
        out.push({ kind: "collapsed", runId: start, count: collapsibleCount });
        for (let k = end - keepTrailing; k < end; k++) {
          out.push({ kind: "row", row: rows[k], idx: k });
        }
      }
    }
    return out;
  }

  let displayedSplitItems = $derived(
    activeDiff
      ? buildCollapsibleItems<SplitDiffRow>(
          activeDiff.splitRows ?? [],
          expandedDiffRuns,
        )
      : [],
  );
  let displayedUnifiedItems = $derived(
    activeDiff
      ? buildCollapsibleItems(activeDiff.lines, expandedDiffRuns)
      : [],
  );

  function expandDiffRun(runId: number): void {
    if (!expandedDiffRuns.includes(runId)) {
      expandedDiffRuns = [...expandedDiffRuns, runId];
    }
  }
  let plainTextTruncated = $derived(
    doc !== null &&
      doc.mode === "plainText" &&
      doc.plainText.length > MAX_PLAIN_TEXT_PREVIEW &&
      !showFullPlainText,
  );
  let displayedPlainText = $derived(
    doc && doc.mode === "plainText"
      ? plainTextTruncated
        ? doc.plainText.slice(0, MAX_PLAIN_TEXT_PREVIEW)
        : doc.plainText
      : "",
  );

  $effect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.dataset.theme = theme;
    }
  });

  onMount(() => {
    loadUiPrefs();

    const syncViewport = () => {
      const nowNarrow = window.innerWidth < NARROW_BREAKPOINT;
      if (nowNarrow && !isNarrow) {
        sidebarOpen = false;
      } else if (!nowNarrow && isNarrow) {
        sidebarOpen = true;
      }
      isNarrow = nowNarrow;
    };
    isNarrow = window.innerWidth < NARROW_BREAKPOINT;
    if (isNarrow) sidebarOpen = false;
    window.addEventListener("resize", syncViewport);

    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
    const onSchemeChange = () => {
      if (theme === "system" && doc?.hasMermaid) {
        void rerenderForTheme();
      }
    };
    mediaQuery.addEventListener("change", onSchemeChange);

    let readerObserver: ResizeObserver | null = null;
    if (readerPaneEl) {
      readerWidth = readerPaneEl.clientWidth || 900;
      readerObserver = new ResizeObserver(() => {
        if (readerPaneEl) readerWidth = readerPaneEl.clientWidth || 900;
      });
      readerObserver.observe(readerPaneEl);
    }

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
        fontSize = clampFontSize(saved.fontSize);
        editorCommand = saved.editorCommand;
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

      const listeners = await Promise.all([
        listen<FileEventPayload>("file-opened", (event) => {
          void openBySessionFileId(event.payload.fileId);
        }),
        listen<string>("open-error", (event) => {
          errorMsg = event.payload;
        }),
        listen<FileEventPayload>("file-changed", (event) => {
          if (doc && doc.fileId === event.payload.fileId && !editMode) {
            void reloadFile(event.payload.fileId, true);
          }
        }),
        listen<boolean>("drag-state", (event) => {
          dragActive = event.payload;
        }),
        listen("inbox-updated", () => {
          scheduleRefreshLists();
        }),
        listen("open-guide", () => {
          openGuide();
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
          errorMsg = startup.errors[startup.errors.length - 1];
        }
        if (startup.fileIds.length > 0) {
          await openBySessionFileId(startup.fileIds[startup.fileIds.length - 1]);
        } else {
          // Restore last opened indexed file on regular launch.
          const last = await invoke<LastFileMeta | null>("get_last_file_meta");
          if (last) {
            await openIndexedFile(last.fileId, undefined, {
              projectName: last.projectName,
              relPath: last.relPath,
            });
          }
        }
      } catch (err) {
        errorMsg = String(err);
      }
    })();

    return () => {
      disposed = true;
      window.removeEventListener("resize", syncViewport);
      mediaQuery.removeEventListener("change", onSchemeChange);
      readerObserver?.disconnect();
      if (refreshTimer) clearTimeout(refreshTimer);
      if (fontSaveTimer) clearTimeout(fontSaveTimer);
      if (copiedTimer) clearTimeout(copiedTimer);
      if (paletteTimer) clearTimeout(paletteTimer);
      if (editorPreviewTimer) clearTimeout(editorPreviewTimer);
      for (const unlisten of unlisteners) unlisten();
    };
  });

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
        docFont: DocFont;
        lineWidth: LineWidth;
        sidebarWidth: number;
        listWidth: number;
      }>;
      if (
        parsed.theme === "system" ||
        parsed.theme === "light" ||
        parsed.theme === "dark"
      ) {
        theme = parsed.theme;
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
      if (parsed.docFont === "serif" || parsed.docFont === "sans") {
        docFont = parsed.docFont;
      }
      if (
        parsed.lineWidth === 60 ||
        parsed.lineWidth === 72 ||
        parsed.lineWidth === 84
      ) {
        lineWidth = parsed.lineWidth;
      }
      if (typeof parsed.sidebarWidth === "number") {
        sidebarWidth = clampSidebarWidth(parsed.sidebarWidth);
      }
      if (typeof parsed.listWidth === "number") {
        listWidth = clampListWidth(parsed.listWidth);
      }
    } catch {
      // Ignore corrupt local UI prefs and keep defaults.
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
          docFont,
          lineWidth,
          sidebarWidth,
          listWidth,
        }),
      );
    } catch {
      // Ignore storage quota errors.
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

  async function persistCoreSettings(): Promise<void> {
    try {
      await invoke("update_settings", {
        settings: {
          sidebarWidth: Math.max(200, Math.min(420, sidebarWidth)),
          fontSize,
          editorCommand,
        },
      });
    } catch {
      // Keep UI responsive on background preference saves.
    }
  }

  function setFontSize(next: number): void {
    fontSize = clampFontSize(next);
    if (fontSaveTimer) clearTimeout(fontSaveTimer);
    fontSaveTimer = setTimeout(() => {
      fontSaveTimer = null;
      void persistCoreSettings();
    }, 250);
  }

  function setEditor(next: string): void {
    editorCommand = next;
    void persistCoreSettings();
  }

  function setTheme(next: ThemePref): void {
    theme = next;
    saveUiPrefs();
    if (doc?.hasMermaid) {
      void rerenderForTheme();
    }
  }

  async function rerenderForTheme(): Promise<void> {
    if (!doc || doc.mode !== "markdown") return;
    const currentDoc = doc;
    const scroller = readerPaneEl;
    const savedScroll = scroller ? scroller.scrollTop : 0;
    const token = ++renderToken;
    docRenderKey += 1;

    await tick();
    if (token !== renderToken || !docArticleEl) return;

    const container = docArticleEl;
    const isStale = () => token !== renderToken;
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
            !isStale()
              ? renderMermaidBlocks(container, isStale, theme)
              : undefined,
          )
          .catch(() => {}),
      );
    }
    restoreScroll(savedScroll);
    await Promise.all(tasks);
    if (!isStale()) restoreScroll(savedScroll);
  }

  function clampBlurRadius(val: number): number {
    return Math.min(MAX_BLUR_RADIUS, Math.max(MIN_BLUR_RADIUS, Math.round(val)));
  }

  function clampBgOpacity(val: number): number {
    return Math.min(MAX_BG_OPACITY, Math.max(MIN_BG_OPACITY, Math.round(val)));
  }

  function applyCornerRadius(radius: number): void {
    if (typeof document === "undefined") return;
    const safe = Number.isFinite(radius) ? Math.max(0, Math.round(radius)) : 0;
    document.documentElement.style.setProperty(
      "--window-corner-radius",
      `${safe}px`,
    );
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  async function refreshHistoryStatus(): Promise<void> {
    try {
      historyStatus = await invoke<HistoryStatus>("get_history_status");
    } catch {
      // Keep previous status if background refresh fails.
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
      errorMsg = String(err);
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
      errorMsg = String(err);
    } finally {
      historyBusy = false;
    }
  }

  function openSettingsModal(): void {
    textPopoverOpen = false;
    paletteOpen = false;
    settingsOpen = true;
    confirmDeleteAllHistory = false;
    void refreshHistoryStatus();
  }

  function guardUnsavedChanges(action: () => void): void {
    if (editMode && editorDirty) {
      pendingDiscardAction = action;
      void tick().then(() => discardCancelBtnEl?.focus());
      return;
    }
    action();
  }

  function closeEditorNow(): void {
    if (editorPreviewTimer) {
      clearTimeout(editorPreviewTimer);
      editorPreviewTimer = null;
    }
    const shouldRefreshView = editorSavedSinceOpen;
    editMode = false;
    editorFileId = null;
    editorFileName = "";
    editorSource = null;
    editorCurrentText = "";
    editorDirty = false;
    editorSaving = false;
    editorConflict = null;
    editorSaveError = null;
    editorNotice = null;
    editorPreviewDoc = null;
    editorSavedSinceOpen = false;
    if (shouldRefreshView && doc && doc.mode === "markdown") {
      void rerenderForTheme();
    } else if (doc && doc.mode === "markdown") {
      void rerenderForTheme();
    }
  }

  function requestCloseEditor(): void {
    guardUnsavedChanges(closeEditorNow);
  }

  async function openEditorMode(): Promise<void> {
    const fileId = activeIndexedFileId;
    if (fileId === null) {
      errorMsg =
        "Editing is available for indexed project files. Add this folder first.";
      return;
    }
    if (editMode && editorFileId === fileId) return;
    errorMsg = null;
    editorSaveError = null;
    editorNotice = null;
    editorConflict = null;
    try {
      const [src] = await Promise.all([
        invoke<EditableSource>("get_file_source", { fileId }),
        refreshHistoryStatus(),
      ]);
      editorFileId = fileId;
      editorFileName = doc?.fileName ?? activeFileMeta?.relPath ?? "document.md";
      editorSource = src;
      editorCurrentText = src.content;
      editorDirty = false;
      editorSavedSinceOpen = false;
      editMode = true;
      textPopoverOpen = false;
      findOpen = false;
      if (editorShowPreview) {
        await runEditorPreviewRender(src.content);
      }
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function toggleEditMode(): Promise<void> {
    if (editMode) {
      requestCloseEditor();
    } else {
      await openEditorMode();
    }
  }

  function scheduleEditorPreview(content: string): void {
    if (!editorShowPreview) return;
    if (editorPreviewTimer) clearTimeout(editorPreviewTimer);
    editorPreviewTimer = setTimeout(() => {
      editorPreviewTimer = null;
      void runEditorPreviewRender(content);
    }, 150);
  }

  async function runEditorPreviewRender(content: string): Promise<void> {
    const seq = ++editorPreviewSeq;
    try {
      const rendered = await invoke<RenderedDocument>("render_preview_markdown", {
        content,
      });
      if (seq !== editorPreviewSeq || !editMode || !editorShowPreview) return;
      editorPreviewDoc = rendered;
      await tick();
      if (seq !== editorPreviewSeq || !editorWrapperEl) return;
      const container = editorWrapperEl.querySelector<HTMLElement>(
        ".editor-preview-doc",
      );
      if (!container) return;
      const isStale = () => seq !== editorPreviewSeq || !editMode;
      const tasks: Promise<void>[] = [];
      if (rendered.localImages.length > 0 && doc) {
        tasks.push(hydratePreviewImages(container, rendered, doc, isStale));
      }
      if (rendered.hasCodeBlocks) {
        tasks.push(
          import("$lib/highlight")
            .then(({ highlightCodeBlocks }) => {
              if (!isStale()) highlightCodeBlocks(container);
            })
            .catch(() => {}),
        );
      }
      await Promise.all(tasks);
    } catch {
      // Leave previous preview visible on transient errors.
    }
  }

  async function hydratePreviewImages(
    container: HTMLElement,
    preview: RenderedDocument,
    currentDoc: RenderedDocument,
    isStale: () => boolean,
  ): Promise<void> {
    const byRelPath = new Map(
      currentDoc.localImages.map((img) => [img.relPath, img.id]),
    );
    const previewById = new Map(
      preview.localImages.map((img) => [img.id, img.relPath]),
    );
    const slots = container.querySelectorAll<HTMLElement>(
      "span.local-image-slot[data-local-image]",
    );
    let totalDecodedBytes = 0;
    for (const slot of slots) {
      if (isStale()) return;
      const rawId = slot.dataset.localImage;
      if (!rawId) continue;
      const previewImgId = Number.parseInt(rawId, 10);
      if (!Number.isInteger(previewImgId) || previewImgId < 0) continue;
      const alt = slot.textContent ?? "";
      const relPath = previewById.get(previewImgId);
      const matchedId = relPath ? byRelPath.get(relPath) : undefined;
      if (matchedId === undefined) {
        slot.className = "local-image-missing";
        slot.textContent = alt
          ? `[save to preview local image: ${alt}]`
          : "[save to preview local image]";
        continue;
      }
      if (totalDecodedBytes >= MAX_TOTAL_IMAGE_BYTES) {
        slot.className = "local-image-missing";
        slot.textContent = alt
          ? `[image skipped (document limit): ${alt}]`
          : "[image skipped (document limit)]";
        continue;
      }
      try {
        const dataUri = await invoke<string>("read_local_image", {
          fileId: currentDoc.fileId,
          imageId: matchedId,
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

  function handleEditorPreviewClick(event: MouseEvent): void {
    const target = event.target as HTMLElement | null;
    if (!target?.closest(".editor-preview-doc a")) return;
    void handleDocumentClick(event);
  }

  async function handleEditorSave(
    content: string,
    expectedHash: string,
  ): Promise<void> {
    if (!editorSource || editorFileId === null || editorSaving) return;
    const fileId = editorFileId;
    const src = editorSource;
    editorSaving = true;
    editorSaveError = null;
    editorNotice = null;
    try {
      const resp = await invoke<SaveFileResponse>("save_file", {
        fileId,
        content,
        expectedHash,
        lineEnding: src.lineEnding,
        trailingNewline: src.trailingNewline,
      });
      if (editorFileId !== fileId) return;
      if (resp.status === "conflict") {
        editorConflict = {
          diskHash: resp.diskHash,
          diskContent: resp.diskContent,
        };
        return;
      }
      editorConflict = null;
      editorSource = {
        ...src,
        content,
        hash: resp.newHash,
        byteLen: resp.byteLen,
      };
      editorDirty = false;
      editorSavedSinceOpen = true;
      if (!resp.backupStored) {
        editorNotice =
          "Saved without a backup copy because version history is off or unavailable.";
      }
      if (doc && activeIndexedFileId === fileId) {
        await reloadFile(doc.fileId, true);
      }
      await Promise.all([refreshLists(), refreshHistoryStatus()]);
    } catch (err) {
      editorSaveError = String(err);
    } finally {
      editorSaving = false;
    }
  }

  async function handleEditorTakeTheirs(): Promise<void> {
    if (editorFileId === null) return;
    editorSaveError = null;
    editorConflict = null;
    editorNotice = null;
    try {
      const src = await invoke<EditableSource>("get_file_source", {
        fileId: editorFileId,
      });
      editorSource = src;
      editorCurrentText = src.content;
      editorDirty = false;
      if (editorShowPreview) {
        await runEditorPreviewRender(src.content);
      }
    } catch (err) {
      editorSaveError = String(err);
    }
  }

  function handleEditorTogglePreview(): void {
    editorShowPreview = !editorShowPreview;
    if (editorShowPreview && editorSource) {
      void runEditorPreviewRender(editorCurrentText || editorSource.content);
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
    if (sorted.length === 1) {
      return [sorted[0].id];
    }
    return [];
  }

  async function openCompareView(targetFileId?: number): Promise<void> {
    const fileId = targetFileId ?? activeIndexedFileId;
    if (fileId === null) {
      errorMsg =
        "Version history is available for indexed project files. Add this folder first.";
      return;
    }
    textPopoverOpen = false;
    settingsOpen = false;
    paletteOpen = false;
    compareFileId = fileId;
    compareFileName = doc?.fileName ?? activeFileMeta?.relPath ?? "document.md";
    compareBanner = null;
    compareRestoredSinceOpen = false;
    compareOpen = true;
    await refreshCompareHistory(fileId);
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
      if (preferredIds === undefined || (nextIds.length === 0 && preferredIds.length > 0)) {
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
      if (seq === compareSeq) {
        compareBanner = String(err);
      }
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
    if (compareFileId === null || !comparePayload || compareSelectedIds.length === 0) {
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
      if (doc && activeIndexedFileId === fileId) {
        await reloadFile(doc.fileId, true);
      }
      if (editMode && editorFileId === fileId && !editorDirty) {
        await handleEditorTakeTheirs();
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
    if (compareRestoredSinceOpen && !editMode && doc && doc.mode === "markdown") {
      compareRestoredSinceOpen = false;
      void rerenderForTheme();
    }
  }

  async function syncWindowAppearance(): Promise<void> {
    try {
      const caps = await invoke<AppearanceCapabilities>("set_window_appearance", {
        translucent: surface === "translucent",
        blurRadius: clampBlurRadius(blurRadius),
      });
      blurAvailable = caps.blurAvailable;
      reduceTransparency = caps.reduceTransparency;
      applyCornerRadius(caps.cornerRadius);
    } catch {
      // Keep CSS appearance responsive even outside native macOS runtime.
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
    if (doc?.hasMermaid) {
      void rerenderForTheme();
    }
  }

  function openGuide(): void {
    textPopoverOpen = false;
    paletteOpen = false;
    settingsOpen = false;
    guideOpen = true;
  }

  function closeGuide(): void {
    guideOpen = false;
    try {
      localStorage.setItem(GUIDE_SEEN_KEY, "1");
    } catch {
      // Ignore storage quota errors.
    }
  }

  async function runTryDemo(): Promise<void> {
    if (demoBusy) return;
    demoBusy = true;
    errorMsg = null;
    try {
      const next = await invoke<DemoState>("try_demo");
      demoState = next;
      await refreshLists();
      if (next.fileId !== null) {
        await openIndexedFile(next.fileId, undefined, {
          projectName: "sample-demo",
          relPath: "plan.md",
        }, next.edited);
      }
    } catch (err) {
      errorMsg = String(err);
    } finally {
      demoBusy = false;
    }
  }

  async function runRemoveDemo(): Promise<void> {
    guardUnsavedChanges(() => {
      void executeRemoveDemo();
    });
  }

  async function executeRemoveDemo(): Promise<void> {
    if (demoBusy) return;
    demoBusy = true;
    errorMsg = null;
    try {
      const oldPid = demoState.projectId;
      const oldFid = demoState.fileId;
      if (oldFid !== null && editMode && editorFileId === oldFid) {
        closeEditorNow();
      }
      await invoke("remove_demo");
      demoState = { exists: false, edited: false, projectId: null, fileId: null };
      if (oldPid !== null && viewMode === oldPid) {
        viewMode = "inbox";
        projectFiles = [];
      }
      if (oldFid !== null && activeIndexedFileId === oldFid) {
        activeIndexedFileId = null;
        activeFileMeta = null;
        activeDiff = null;
        showDiff = false;
        doc = null;
      }
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      demoBusy = false;
    }
  }

  function setDocFont(next: DocFont): void {
    docFont = next;
    saveUiPrefs();
  }

  function setLineWidth(next: LineWidth): void {
    lineWidth = next;
    saveUiPrefs();
  }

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
      const [nextProjects, nextInbox] = await Promise.all([
        invoke<ProjectSummary[]>("list_projects"),
        invoke<FileRow[]>("list_inbox"),
      ]);
      if (seq !== listSeq) return;
      projects = nextProjects;
      inboxFiles = nextInbox;

      if (targetMode === "all") {
        const nextAll = await invoke<FileRow[]>("list_all_files");
        if (seq !== listSeq) return;
        allFiles = nextAll;
      } else if (typeof targetMode === "number") {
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
      if (seq === listSeq) errorMsg = String(err);
    }
  }

  async function switchView(next: ViewMode): Promise<void> {
    viewMode = next;
    selectedIndex = 0;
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
      if (seq === listSeq) errorMsg = String(err);
    }
  }

  async function addFolder(): Promise<void> {
    errorMsg = null;
    try {
      const added = await invoke<ProjectSummary | null>("add_project_folder");
      if (added) {
        await refreshLists();
      }
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function addClaudePlans(): Promise<void> {
    errorMsg = null;
    try {
      await invoke<ProjectSummary>("add_claude_plans_folder");
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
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
      errorMsg = String(err);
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
      errorMsg = String(err);
    }
  }

  async function markAllRead(): Promise<void> {
    try {
      await invoke("mark_all_read", {
        projectId: typeof viewMode === "number" ? viewMode : null,
      });
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function markCurrentReviewed(): Promise<void> {
    const targetId = activeIndexedFileId;
    if (targetId === null) return;
    errorMsg = null;
    try {
      await invoke("mark_reviewed", { fileId: targetId });
      activeDiff = null;
      showDiff = false;
      activeHunk = 0;
      expandedDiffRuns = [];
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function markCurrentUnread(): Promise<void> {
    const targetId =
      activeIndexedFileId ?? visibleFiles[selectedIndex]?.id ?? null;
    if (targetId === null) return;
    try {
      await invoke("mark_unread", { fileId: targetId });
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function openInEditor(): Promise<void> {
    errorMsg = null;
    try {
      const fallbackIndexed =
        activeIndexedFileId === null && doc === null
          ? (visibleFiles[selectedIndex]?.id ?? null)
          : activeIndexedFileId;
      await invoke("open_in_editor", {
        indexedFileId: fallbackIndexed,
        sessionFileId: fallbackIndexed === null && doc ? doc.fileId : null,
      });
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function applyDocument(
    next: RenderedDocument,
    preserveScroll: boolean,
  ): Promise<void> {
    const scroller = readerPaneEl;
    const savedScroll = preserveScroll && scroller ? scroller.scrollTop : 0;

    doc = next;
    showFullPlainText = false;
    errorMsg = null;
    fileMissing = false;
    linkError = null;
    pendingUrl = null;
    pendingUrlHost = null;
    pendingUrlHasUserinfo = false;
    docRenderKey += 1;
    const token = ++renderToken;

    await tick();
    if (token !== renderToken || next.mode !== "markdown" || !docArticleEl) {
      if (preserveScroll) restoreScroll(savedScroll);
      return;
    }

    const container = docArticleEl;
    const isStale = () => token !== renderToken;
    const tasks: Promise<void>[] = [];

    if (next.localImages.length > 0) {
      tasks.push(hydrateLocalImages(container, next.fileId, isStale));
    }

    if (next.hasCodeBlocks) {
      tasks.push(
        import("$lib/highlight")
          .then(({ highlightCodeBlocks }) => {
            if (!isStale()) highlightCodeBlocks(container);
          })
          .catch(() => {
            // Keep plain monospace code readable.
          }),
      );
    }

    if (next.hasMermaid) {
      tasks.push(
        import("$lib/mermaid")
          .then(({ renderMermaidBlocks }) =>
            !isStale()
              ? renderMermaidBlocks(container, isStale, theme)
              : undefined,
          )
          .catch(() => {
            // Keep escaped diagram source readable.
          }),
      );
    }

    if (preserveScroll) {
      restoreScroll(savedScroll);
      await Promise.all(tasks);
      if (!isStale()) restoreScroll(savedScroll);
    } else if (scroller) {
      scroller.scrollTop = 0;
    }
  }

  function restoreScroll(targetY: number): void {
    const scroller = readerPaneEl;
    if (!scroller) return;
    const maxScroll = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
    scroller.scrollTop = Math.min(targetY, maxScroll);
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
        if (!SAFE_DATA_URI.test(dataUri)) {
          throw new Error("Blocked unexpected image data.");
        }
        const approxBytes = Math.floor((dataUri.length * 3) / 4);
        totalDecodedBytes += approxBytes;
        if (totalDecodedBytes > MAX_TOTAL_IMAGE_BYTES) {
          slot.className = "local-image-missing";
          slot.textContent = alt
            ? `[image skipped (document limit): ${alt}]`
            : "[image skipped (document limit)]";
          continue;
        }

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

  async function toggleDiffView(): Promise<void> {
    if (!activeDiff && activeIndexedFileId !== null) {
      const seq = ++diffSeq;
      const targetId = activeIndexedFileId;
      try {
        const fetched = await invoke<DocumentDiff | null>("get_indexed_diff", {
          fileId: targetId,
        });
        if (seq !== diffSeq || activeIndexedFileId !== targetId) return;
        activeDiff = fetched;
      } catch (err) {
        if (seq === diffSeq) errorMsg = String(err);
        return;
      }
    }
    if (!activeDiff || activeDiff.hunkCount === 0) return;
    showDiff = !showDiff;
    if (showDiff) {
      activeHunk = 0;
      await scrollToHunk(0);
    }
  }

  async function jumpHunk(delta: 1 | -1): Promise<void> {
    if (!activeDiff || activeDiff.hunkCount === 0) return;
    if (!showDiff) {
      showDiff = true;
      activeHunk = delta === 1 ? 0 : activeDiff.hunkCount - 1;
    } else {
      activeHunk =
        (activeHunk + delta + activeDiff.hunkCount) % activeDiff.hunkCount;
    }
    await scrollToHunk(activeHunk);
  }

  async function scrollToHunk(hunkIndex: number): Promise<void> {
    await tick();
    const target = readerPaneEl?.querySelector<HTMLElement>(
      `[data-hunk-start="${hunkIndex}"]`,
    );
    target?.scrollIntoView({ block: "center" });
  }

  function isFirstRowOfSplitHunk(rows: SplitDiffRow[], idx: number): boolean {
    const hunk = rows[idx]?.hunkIndex;
    if (hunk === null) return false;
    return idx === 0 || rows[idx - 1]?.hunkIndex !== hunk;
  }

  function isFirstLineOfHunk(diff: DocumentDiff, idx: number): boolean {
    const hunk = diff.lines[idx]?.hunkIndex;
    if (hunk === null) return false;
    return idx === 0 || diff.lines[idx - 1]?.hunkIndex !== hunk;
  }

  async function loadComments(fileId: number | null): Promise<void> {
    const seq = ++commentsSeq;
    if (fileId === null) {
      comments = [];
      commentDraft = null;
      selectedDiffRange = null;
      return;
    }
    try {
      const rows = await invoke<CommentRow[]>("list_comments", { fileId });
      if (seq === commentsSeq && activeIndexedFileId === fileId) {
        comments = rows;
      }
    } catch {
      if (seq === commentsSeq && activeIndexedFileId === fileId) {
        comments = [];
      }
    }
  }

  function handleDiffLineClick(idx: number, event: MouseEvent): void {
    if (event.shiftKey && selectedDiffRange !== null) {
      selectedDiffRange = {
        startIdx: Math.min(selectedDiffRange.startIdx, idx),
        endIdx: Math.max(selectedDiffRange.startIdx, idx),
      };
    } else if (
      selectedDiffRange &&
      selectedDiffRange.startIdx === idx &&
      selectedDiffRange.endIdx === idx
    ) {
      selectedDiffRange = null;
    } else {
      selectedDiffRange = { startIdx: idx, endIdx: idx };
    }
  }

  function openCommentComposer(): void {
    if (activeIndexedFileId === null) {
      errorMsg = "Comments are saved for indexed project files. Add this folder first.";
      return;
    }

    const selection = window.getSelection()?.toString().trim() ?? "";
    let quote = selection;
    let lineStart: number | null = null;
    let lineEnd: number | null = null;

    if (!quote && showDiff && activeDiff && selectedDiffRange) {
      const slice = activeDiff.lines.slice(
        selectedDiffRange.startIdx,
        selectedDiffRange.endIdx + 1,
      );
      quote = slice.map((l) => l.text).join("\n").trim();
      const nums = slice
        .map((l) => (l.kind === "delete" ? l.oldLine : l.newLine))
        .filter((n): n is number => n !== null);
      if (nums.length > 0) {
        lineStart = Math.min(...nums);
        lineEnd = Math.max(...nums);
      }
    }

    if (!quote && showDiff && activeDiff) {
      const hunkLines = activeDiff.lines.filter((l) => l.hunkIndex === activeHunk);
      if (hunkLines.length > 0) {
        quote = hunkLines.map((l) => l.text).join("\n").trim();
        const nums = hunkLines
          .map((l) => (l.kind === "delete" ? l.oldLine : l.newLine))
          .filter((n): n is number => n !== null);
        if (nums.length > 0) {
          lineStart = Math.min(...nums);
          lineEnd = Math.max(...nums);
        }
      }
    }

    if (!quote) {
      errorMsg = "Select lines or text first, then press c to comment.";
      return;
    }

    errorMsg = null;
    showComments = true;
    commentDraft = { quote, lineStart, lineEnd, body: "" };
    void tick().then(() => {
      commentsSectionEl?.scrollIntoView({ block: "nearest" });
      commentTextareaEl?.focus();
    });
  }

  async function submitComment(): Promise<void> {
    if (!commentDraft || activeIndexedFileId === null) return;
    if (!commentDraft.body.trim()) return;
    errorMsg = null;
    try {
      await invoke<CommentRow>("add_comment", {
        fileId: activeIndexedFileId,
        quote: commentDraft.quote,
        heading: null,
        lineStart: commentDraft.lineStart,
        lineEnd: commentDraft.lineEnd,
        body: commentDraft.body,
      });
      commentDraft = null;
      selectedDiffRange = null;
      await loadComments(activeIndexedFileId);
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function toggleCommentResolved(comment: CommentRow): Promise<void> {
    const next = comment.status === "resolved" ? "open" : "resolved";
    try {
      await invoke("set_comment_status", { commentId: comment.id, status: next });
      await loadComments(activeIndexedFileId);
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function removeComment(commentId: number): Promise<void> {
    try {
      await invoke("delete_comment", { commentId });
      await loadComments(activeIndexedFileId);
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function copyCommentsForAgent(): Promise<void> {
    if (activeIndexedFileId === null) return;
    errorMsg = null;
    try {
      await invoke<CopiedFeedback>("copy_comments_for_agent", {
        fileId: activeIndexedFileId,
      });
      copiedFeedback = true;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copiedTimer = null;
        copiedFeedback = false;
      }, 1800);
    } catch (err) {
      errorMsg = String(err);
    }
  }

  function formatCommentLocation(comment: CommentRow): string {
    const lines =
      comment.lineStart !== null && comment.lineEnd !== null
        ? comment.lineStart === comment.lineEnd
          ? `Line ${comment.lineStart}`
          : `Lines ${comment.lineStart}-${comment.lineEnd}`
        : comment.lineStart !== null
          ? `Line ${comment.lineStart}`
          : "Selection";
    return comment.heading ? `${lines} · ${comment.heading}` : lines;
  }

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
        id: "act-mark-all-read",
        label: "Mark all read",
        hint: "",
        run: () => void markAllRead(),
      },
      { id: "act-open", label: "Open file…", hint: "⌘O", run: () => void openFile() },
      {
        id: "act-sidebar",
        label: sidebarOpen ? "Hide sidebar" : "Show sidebar",
        hint: "⌘\\",
        run: () => {
          sidebarOpen = !sidebarOpen;
        },
      },
      {
        id: "act-settings",
        label: "Open Settings",
        hint: "⌘,",
        run: () => {
          settingsOpen = true;
        },
      },
    ];
    if (activeIndexedFileId !== null) {
      base.unshift(
        {
          id: "act-history",
          label: "Version history",
          hint: "",
          run: () => void openCompareView(),
        },
        {
          id: "act-edit-source",
          label: editMode ? "Close source editor" : "Edit source",
          hint: "⌘E",
          run: () => void toggleEditMode(),
        },
      );
    }
    if (activeDiff && activeDiff.hunkCount > 0) {
      base.unshift({
        id: "act-diff",
        label: showDiff ? "Switch to rendered view" : "Show changes diff",
        hint: "d",
        run: () => void toggleDiffView(),
      });
    }
    if (openCommentCount > 0 && activeIndexedFileId !== null) {
      base.unshift({
        id: "act-copy",
        label: `Copy comments for agent (${openCommentCount})`,
        hint: "",
        run: () => void copyCommentsForAgent(),
      });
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
    ...paletteActions.map((a) => ({ kind: "action" as const, ...a })),
  ]);

  function openPalette(): void {
    textPopoverOpen = false;
    settingsOpen = false;
    paletteOpen = true;
    paletteQuery = "";
    paletteIndex = 0;
    void runPaletteSearch("");
    void tick().then(() => paletteInputEl?.focus());
  }

  function closePalette(): void {
    paletteOpen = false;
    if (paletteTimer) {
      clearTimeout(paletteTimer);
      paletteTimer = null;
    }
  }

  function schedulePaletteSearch(nextQuery: string): void {
    paletteQuery = nextQuery;
    paletteIndex = 0;
    if (paletteTimer) clearTimeout(paletteTimer);
    paletteTimer = setTimeout(() => {
      void runPaletteSearch(nextQuery);
    }, 100);
  }

  async function runPaletteSearch(q: string): Promise<void> {
    const seq = ++paletteSeq;
    try {
      const hits = await invoke<SearchHit[]>("search_files", { query: q });
      if (seq === paletteSeq) {
        paletteHits = hits;
        paletteIndex = 0;
      }
    } catch {
      if (seq === paletteSeq) paletteHits = [];
    }
  }

  function executePaletteItem(item: PaletteItem): void {
    closePalette();
    if (item.kind === "action") {
      item.run();
    } else {
      void openIndexedFile(item.hit.fileId, undefined, {
        projectName: item.hit.projectName,
        relPath: item.hit.relPath,
      });
    }
  }

  function handlePaletteKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      closePalette();
      return;
    }
    if (
      event.key === "ArrowDown" ||
      (event.ctrlKey && event.key.toLowerCase() === "j")
    ) {
      event.preventDefault();
      if (paletteItems.length > 0) {
        paletteIndex = (paletteIndex + 1) % paletteItems.length;
      }
      return;
    }
    if (
      event.key === "ArrowUp" ||
      (event.ctrlKey && event.key.toLowerCase() === "k")
    ) {
      event.preventDefault();
      if (paletteItems.length > 0) {
        paletteIndex =
          (paletteIndex - 1 + paletteItems.length) % paletteItems.length;
      }
      return;
    }
    if (event.key === "Enter") {
      const item = paletteItems[paletteIndex];
      if (item) {
        event.preventDefault();
        executePaletteItem(item);
      }
    }
  }

  function runFind(backwards: boolean): void {
    const q = findQuery.trim();
    if (!q) return;
    // Standard browser text-find in WebView (does not mutate sanitized HTML).
    const win = window as unknown as {
      find?: (
        str: string,
        caseSensitive?: boolean,
        backwards?: boolean,
        wrapAround?: boolean,
      ) => boolean;
    };
    win.find?.(q, false, backwards, true);
  }

  async function openIndexedFile(
    fileId: number,
    index?: number,
    fallbackMeta?: { projectName: string; relPath: string },
    forceDiff = false,
  ): Promise<void> {
    if (editMode && editorDirty && fileId !== editorFileId) {
      guardUnsavedChanges(() => {
        closeEditorNow();
        void executeOpenIndexedFile(fileId, index, fallbackMeta, forceDiff);
      });
      return;
    }
    if (editMode && fileId !== editorFileId) {
      closeEditorNow();
    }
    await executeOpenIndexedFile(fileId, index, fallbackMeta, forceDiff);
  }

  async function executeOpenIndexedFile(
    fileId: number,
    index?: number,
    fallbackMeta?: { projectName: string; relPath: string },
    forceDiff = false,
  ): Promise<void> {
    if (typeof index === "number") selectedIndex = index;
    const row = visibleFiles.find((f) => f.id === fileId) ?? null;
    const seq = ++openSeq;
    loading = true;
    errorMsg = null;
    try {
      const result = await invoke<IndexedOpenResult>("open_indexed_file", {
        fileId,
      });
      if (seq !== openSeq) return;
      activeIndexedFileId = result.indexedFileId;
      activeFileMeta = row
        ? { projectName: row.projectName, relPath: row.relPath }
        : (fallbackMeta ?? null);
      activeDiff = result.diff;
      expandedDiffRuns = [];
      showDiff = forceDiff
        ? !!(result.diff && result.diff.hunkCount > 0)
        : !!(result.diff && result.diff.hunkCount > 0);
      activeHunk = 0;
      commentDraft = null;
      selectedDiffRange = null;
      await applyDocument(result.document, false);
      if (seq !== openSeq) return;
      await loadComments(result.indexedFileId);
      if (seq !== openSeq) return;
      if (comments.some((c) => c.status !== "resolved")) {
        showComments = true;
      }
      if (showDiff) {
        await scrollToHunk(0);
      }
      await refreshLists();
    } catch (err) {
      if (seq === openSeq) errorMsg = String(err);
    } finally {
      if (seq === openSeq) loading = false;
    }
  }

  async function openBySessionFileId(fileId: number): Promise<void> {
    if (editMode && editorDirty) {
      guardUnsavedChanges(() => {
        closeEditorNow();
        void executeOpenBySessionFileId(fileId);
      });
      return;
    }
    if (editMode) closeEditorNow();
    await executeOpenBySessionFileId(fileId);
  }

  async function executeOpenBySessionFileId(fileId: number): Promise<void> {
    const seq = ++openSeq;
    loading = true;
    errorMsg = null;
    try {
      const next = await invoke<RenderedDocument>("get_document", { fileId });
      if (seq !== openSeq) return;
      activeIndexedFileId = null;
      activeFileMeta = null;
      activeDiff = null;
      expandedDiffRuns = [];
      showDiff = false;
      activeHunk = 0;
      showComments = false;
      await loadComments(null);
      await applyDocument(next, false);
    } catch (err) {
      if (seq === openSeq) errorMsg = String(err);
    } finally {
      if (seq === openSeq) loading = false;
    }
  }

  async function reloadFile(
    fileId: number,
    preserveScroll: boolean,
  ): Promise<void> {
    const seq = ++openSeq;
    const expectedIndexed = activeIndexedFileId;
    try {
      if (expectedIndexed !== null) {
        const result = await invoke<IndexedReloadResult>(
          "reload_indexed_document",
          {
            fileId,
            indexedFileId: expectedIndexed,
          },
        );
        if (seq !== openSeq || activeIndexedFileId !== expectedIndexed) return;
        if (result.status === "missing") {
          fileMissing = true;
        } else if (result.status === "updated" && result.document) {
          activeDiff = result.diff;
          expandedDiffRuns = [];
          if (result.diff && result.diff.hunkCount > 0 && !showDiff) {
            showDiff = true;
            activeHunk = 0;
          } else if (!result.diff || result.diff.hunkCount === 0) {
            showDiff = false;
          }
          await applyDocument(result.document, preserveScroll);
          await loadComments(expectedIndexed);
        } else if (result.status === "unchanged" && fileMissing) {
          fileMissing = false;
        }
        return;
      }

      const result = await invoke<ReloadResult>("reload_document", { fileId });
      if (seq !== openSeq) return;
      if (result.status === "missing") {
        fileMissing = true;
      } else if (result.status === "updated") {
        await applyDocument(result.document, preserveScroll);
      } else if (result.status === "unchanged" && fileMissing) {
        fileMissing = false;
      }
    } catch (err) {
      if (seq === openSeq) errorMsg = String(err);
    }
  }

  async function openFile(): Promise<void> {
    if (editMode && editorDirty) {
      guardUnsavedChanges(() => {
        closeEditorNow();
        void executeOpenFile();
      });
      return;
    }
    await executeOpenFile();
  }

  async function executeOpenFile(): Promise<void> {
    if (loading) return;
    if (editMode) closeEditorNow();
    const seq = ++openSeq;
    loading = true;
    errorMsg = null;
    try {
      const picked = await invoke<RenderedDocument | null>(
        "pick_and_open_markdown",
      );
      if (seq !== openSeq) return;
      if (picked) {
        activeIndexedFileId = null;
        activeFileMeta = null;
        activeDiff = null;
        expandedDiffRuns = [];
        showDiff = false;
        activeHunk = 0;
        showComments = false;
        await loadComments(null);
        await applyDocument(picked, false);
      }
    } catch (err) {
      if (seq === openSeq) errorMsg = String(err);
    } finally {
      if (seq === openSeq) loading = false;
    }
  }

  async function handleDocumentClick(event: MouseEvent): Promise<void> {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest("a");
    if (!anchor) return;

    event.preventDefault();
    const href = anchor.getAttribute("href")?.trim() ?? "";
    if (!href || !ALLOWED_LINK_SCHEME.test(href)) {
      errorMsg =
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
      errorMsg = String(err);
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
    const url = pendingUrl;
    try {
      await invoke("open_external_url", { url });
      closeLinkModal();
    } catch (err) {
      linkError = String(err);
    }
  }

  function startResize(
    which: "sidebar" | "list",
    event: PointerEvent,
  ): void {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = which === "sidebar" ? sidebarWidth : listWidth;
    resizingCol = which;

    const onMove = (moveEvent: PointerEvent) => {
      const next = startWidth + (moveEvent.clientX - startX);
      if (which === "sidebar") {
        sidebarWidth = clampSidebarWidth(next);
      } else {
        listWidth = clampListWidth(next);
      }
    };
    const onUp = () => {
      resizingCol = null;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      saveUiPrefs();
      if (which === "sidebar") void persistCoreSettings();
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function handleSplitterKeydown(
    which: "sidebar" | "list",
    event: KeyboardEvent,
  ): void {
    const delta =
      event.key === "ArrowLeft" ? -16 : event.key === "ArrowRight" ? 16 : 0;
    if (delta === 0) return;
    event.preventDefault();
    if (which === "sidebar") {
      sidebarWidth = clampSidebarWidth(sidebarWidth + delta);
      void persistCoreSettings();
    } else {
      listWidth = clampListWidth(listWidth + delta);
    }
    saveUiPrefs();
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
    if (pendingDiscardAction !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        pendingDiscardAction = null;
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
      if (textPopoverOpen) {
        event.preventDefault();
        textPopoverOpen = false;
        return;
      }
      if (paletteOpen) {
        event.preventDefault();
        closePalette();
        return;
      }
      if (findOpen) {
        event.preventDefault();
        findOpen = false;
        return;
      }
      if (settingsOpen) {
        event.preventDefault();
        settingsOpen = false;
        return;
      }
      if (editMode) {
        event.preventDefault();
        requestCloseEditor();
        return;
      }
      if (commentDraft !== null) {
        event.preventDefault();
        commentDraft = null;
        return;
      }
      if (showDiff) {
        event.preventDefault();
        showDiff = false;
        return;
      }
    }

    if (event.metaKey || event.ctrlKey) {
      const key = event.key;
      if (key === ",") {
        event.preventDefault();
        if (settingsOpen) {
          settingsOpen = false;
        } else {
          openSettingsModal();
        }
        return;
      }
      if (key.toLowerCase() === "e" && !event.shiftKey && !event.altKey) {
        if (activeIndexedFileId !== null) {
          event.preventDefault();
          void toggleEditMode();
        }
        return;
      }
      if (key.toLowerCase() === "k" && !event.shiftKey) {
        event.preventDefault();
        if (paletteOpen) {
          closePalette();
        } else {
          openPalette();
        }
        return;
      }
      if (key.toLowerCase() === "f" && !event.shiftKey && doc && !editMode) {
        event.preventDefault();
        findOpen = true;
        void tick().then(() => {
          findInputEl?.focus();
          findInputEl?.select();
        });
        return;
      }
      if (key === "=" || key === "+") {
        event.preventDefault();
        setFontSize(fontSize + 1);
        return;
      }
      if (key === "-") {
        event.preventDefault();
        setFontSize(fontSize - 1);
        return;
      }
      if (key === "0") {
        event.preventDefault();
        setFontSize(DEFAULT_FONT_SIZE);
        return;
      }
      if (key === "\\") {
        event.preventDefault();
        sidebarOpen = !sidebarOpen;
        return;
      }
      if (key.toLowerCase() === "o" && !event.shiftKey) {
        event.preventDefault();
        void openFile();
        return;
      }
      if (key.toLowerCase() === "r" && !event.shiftKey && doc && !editMode) {
        event.preventDefault();
        void reloadFile(doc.fileId, true);
        return;
      }
      return;
    }

    if (
      editMode ||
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
      const focused = document.activeElement;
      if (focused && (focused.tagName === "BUTTON" || focused.tagName === "A")) {
        return;
      }
      const item = visibleFiles[selectedIndex];
      if (item) {
        event.preventDefault();
        void openIndexedFile(item.id, selectedIndex);
      }
    } else if (event.key === "u") {
      if (activeIndexedFileId !== null || visibleFiles[selectedIndex]) {
        event.preventDefault();
        void markCurrentUnread();
      }
    } else if (event.key === "e") {
      if (doc || visibleFiles[selectedIndex]) {
        event.preventDefault();
        void openInEditor();
      }
    } else if (event.key === "d") {
      if (activeDiff && activeDiff.hunkCount > 0) {
        event.preventDefault();
        void toggleDiffView();
      }
    } else if (event.key === "r" && !event.shiftKey) {
      if (activeIndexedFileId !== null && (activeDiff?.hunkCount ?? 0) > 0) {
        event.preventDefault();
        void markCurrentReviewed();
      }
    } else if (event.key === "n") {
      if (activeDiff && activeDiff.hunkCount > 0) {
        event.preventDefault();
        void jumpHunk(1);
      }
    } else if (event.key === "p") {
      if (activeDiff && activeDiff.hunkCount > 0) {
        event.preventDefault();
        void jumpHunk(-1);
      }
    } else if (event.key === "c" && !event.shiftKey) {
      if (doc && activeIndexedFileId !== null) {
        event.preventDefault();
        openCommentComposer();
      }
    } else if (event.key === "C" && event.shiftKey) {
      if (doc && activeIndexedFileId !== null) {
        event.preventDefault();
        showComments = !showComments;
      }
    }
  }
</script>

<svelte:window
  onkeydown={handleKeydown}
  onclick={(e) => {
    if (
      textPopoverOpen &&
      !(e.target as HTMLElement | null)?.closest(".text-menu-wrap")
    ) {
      textPopoverOpen = false;
    }
  }}
/>

<div
  class={["workspace", { resizing: resizingCol !== null, hidden: compareOpen }]}
  style={`--bg-alpha: ${bgOpacity}%;`}
>
  {#if sidebarOpen}
    <aside
      class={["col-sidebar", { translucent: sidebarTranslucent }]}
      style:width={`${sidebarWidth}px`}
      aria-label="Sidebar"
    >
      <div class="top-row sidebar-top" data-tauri-drag-region>
        <button
          type="button"
          class="icon-btn"
          onclick={() => (sidebarOpen = false)}
          aria-label="Toggle sidebar"
          data-tooltip
        >
          <PanelLeft size={16} strokeWidth={1.75} />
        </button>
      </div>

      <nav class="sidebar-nav" aria-label="Views">
        <button
          type="button"
          class={["sidebar-row", { selected: viewMode === "inbox" }]}
          onclick={() => switchView("inbox")}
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
          onclick={() => switchView("all")}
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
              <button
                type="button"
                class={[
                  "sidebar-row",
                  { selected: viewMode === project.id, muted: project.muted },
                ]}
                onclick={() => switchView(project.id)}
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
            {/each}
          </div>
        {/if}
      </nav>

      <div class="sidebar-footer">
        <button
          type="button"
          class="sidebar-row footer-add"
          onclick={addFolder}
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
          onclick={() => {
            textPopoverOpen = false;
            settingsOpen = true;
          }}
          aria-label="Settings"
          data-tooltip
        >
          <Settings size={16} strokeWidth={1.75} />
        </button>
      </div>
    </aside>

    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="divider"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuemin={MIN_SIDEBAR_WIDTH}
      aria-valuemax={MAX_SIDEBAR_WIDTH}
      aria-valuenow={sidebarWidth}
      tabindex="0"
      onpointerdown={(e) => startResize("sidebar", e)}
      onkeydown={(e) => handleSplitterKeydown("sidebar", e)}
    ></div>
  {/if}

  <section
    class={["col-list", { translucent: listTranslucent }]}
    style:width={`${listWidth}px`}
    aria-label="File list"
  >
    <div
      class={["top-row", "list-top", { "traffic-inset": !sidebarOpen }]}
      data-tauri-drag-region
    >
      {#if !sidebarOpen}
        <button
          type="button"
          class="icon-btn"
          onclick={() => (sidebarOpen = true)}
          aria-label="Toggle sidebar"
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
    {:else if visibleFiles.length === 0}
      <div class="list-empty">
        <span class="muted-text">
          {viewMode === "inbox" ? "Nothing new" : "No Markdown files"}
        </span>
      </div>
    {:else}
      <VirtualList
        items={visibleFiles}
        {selectedIndex}
        activeFileId={activeIndexedFileId}
        onSelect={(idx) => (selectedIndex = idx)}
        onOpen={(fid, idx) => void openIndexedFile(fid, idx)}
        onOpenDiff={(fid, idx) => void openIndexedFile(fid, idx, undefined, true)}
      />
    {/if}
  </section>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="divider"
    role="separator"
    aria-orientation="vertical"
    aria-label="Resize file list"
    aria-valuemin={MIN_LIST_WIDTH}
    aria-valuemax={MAX_LIST_WIDTH}
    aria-valuenow={listWidth}
    tabindex="0"
    onpointerdown={(e) => startResize("list", e)}
    onkeydown={(e) => handleSplitterKeydown("list", e)}
  ></div>

  <main
    class={["col-reader", { translucent: readerTranslucent }]}
    aria-label="Document reader"
  >
    <header class="top-row reader-top" data-tauri-drag-region>
      <div class="reader-title-group" data-tauri-drag-region>
        {#if doc}
          <span class="reader-filename" data-tauri-drag-region>
            {doc.fileName}
          </span>
          {#if readerPathText}
            <span class="reader-path" data-tauri-drag-region>
              {readerPathText}
            </span>
          {/if}
        {/if}
      </div>

      <div class="reader-actions">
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
          onclick={openPalette}
          aria-label="Search"
          data-tooltip
        >
          <Search size={16} strokeWidth={1.75} />
        </button>

        {#if doc}
          {#if activeDiff && activeDiff.hunkCount > 0}
            <button
              type="button"
              class={["icon-btn", { "icon-btn-active": showDiff }]}
              onclick={() => void toggleDiffView()}
              aria-label="Show changes"
              aria-pressed={showDiff}
              data-tooltip
            >
              <FileDiff size={16} strokeWidth={1.75} />
            </button>
          {/if}

          {#if activeIndexedFileId !== null}
            <button
              type="button"
              class={["icon-btn", { "icon-btn-active": editMode }]}
              onclick={() => void toggleEditMode()}
              aria-label="Edit (Cmd+E)"
              aria-pressed={editMode}
              data-tooltip
            >
              <Pencil size={16} strokeWidth={1.75} />
            </button>

            <button
              type="button"
              class={["icon-btn", { "icon-btn-active": compareOpen }]}
              onclick={() => void openCompareView()}
              aria-label="History"
              data-tooltip
            >
              <History size={16} strokeWidth={1.75} />
            </button>

            <button
              type="button"
              class="icon-btn"
              onclick={openCommentComposer}
              aria-label="Add comment"
              data-tooltip
            >
              <MessageSquarePlus size={16} strokeWidth={1.75} />
            </button>

            <button
              type="button"
              class={["icon-btn", { "icon-btn-active": showComments }]}
              onclick={() => (showComments = !showComments)}
              aria-label="Comments"
              aria-expanded={showComments}
              data-tooltip
            >
              <MessageSquare size={16} strokeWidth={1.75} />
            </button>
          {/if}

          <button
            type="button"
            class="icon-btn"
            onclick={markCurrentUnread}
            disabled={activeIndexedFileId === null}
            aria-label="Mark unread"
            data-tooltip
          >
            <Mail size={16} strokeWidth={1.75} />
          </button>

          <button
            type="button"
            class="icon-btn"
            onclick={openInEditor}
            aria-label="Open in editor"
            data-tooltip
          >
            <SquarePen size={16} strokeWidth={1.75} />
          </button>

          <div class="text-menu-wrap">
            <button
              type="button"
              class="icon-btn"
              onclick={() => (textPopoverOpen = !textPopoverOpen)}
              aria-label="Text size"
              aria-expanded={textPopoverOpen}
              data-tooltip
            >
              <ALargeSmall size={16} strokeWidth={1.75} />
            </button>

            {#if textPopoverOpen}
              <div class="text-popover" role="menu" aria-label="Reading text">
                <div class="popover-row">
                  <span class="popover-label">Size</span>
                  <div class="stepper">
                    <button
                      type="button"
                      class="icon-btn"
                      onclick={() => setFontSize(fontSize - 1)}
                      disabled={fontSize <= MIN_FONT_SIZE}
                      aria-label="Decrease text size"
                      data-tooltip
                    >
                      <Minus size={16} strokeWidth={1.75} />
                    </button>
                    <span class="stepper-value">{fontSize}px</span>
                    <button
                      type="button"
                      class="icon-btn"
                      onclick={() => setFontSize(fontSize + 1)}
                      disabled={fontSize >= MAX_FONT_SIZE}
                      aria-label="Increase text size"
                      data-tooltip
                    >
                      <Plus size={16} strokeWidth={1.75} />
                    </button>
                  </div>
                </div>

                <div class="popover-row">
                  <span class="popover-label">Font</span>
                  <div class="segmented" role="group" aria-label="Font">
                    <button
                      type="button"
                      class={["seg-opt", { active: docFont === "serif" }]}
                      onclick={() => setDocFont("serif")}
                    >
                      Serif
                    </button>
                    <button
                      type="button"
                      class={["seg-opt", { active: docFont === "sans" }]}
                      onclick={() => setDocFont("sans")}
                    >
                      Sans
                    </button>
                  </div>
                </div>
              </div>
            {/if}
          </div>
        {/if}

        {#if !sidebarOpen}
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
      </div>
    </header>

    {#if editMode && editorSource && editorFileId !== null}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="editor-host-wrap"
        style={`--doc-font-size: ${fontSize}px; --doc-font-family: ${docFontStack}; --doc-max-width: ${lineWidth}ch;`}
        bind:this={editorWrapperEl}
        onclick={handleEditorPreviewClick}
      >
        {#if editorNotice}
          <div class="editor-notice-strip" role="status">
            <span>{editorNotice}</span>
            <button
              type="button"
              class="btn"
              onclick={() => (editorNotice = null)}
            >
              Dismiss
            </button>
          </div>
        {/if}
        {#key editorFileId}
          <EditorPane
            fileName={editorFileName}
            source={editorSource}
            saving={editorSaving}
            historyBackupAvailable={historyStatus.enabled && historyStatus.healthy}
            conflict={editorConflict}
            saveError={editorSaveError}
            previewDoc={editorPreviewDoc}
            showPreview={editorShowPreview}
            onDirtyChange={(d) => {
              editorDirty = d;
            }}
            onContentChange={(text) => {
              editorCurrentText = text;
              scheduleEditorPreview(text);
            }}
            onSave={(content, expectedHash) => {
              void handleEditorSave(content, expectedHash);
            }}
            onTakeTheirs={() => {
              void handleEditorTakeTheirs();
            }}
            onCompareConflict={() => {
              void openCompareView(editorFileId ?? undefined);
            }}
            onTogglePreview={handleEditorTogglePreview}
            onClose={requestCloseEditor}
          />
        {/key}
      </div>
    {:else}
    <div class="reader-scroll" bind:this={readerPaneEl}>
      {#if findOpen && doc}
        <div class="find-bar" role="search" aria-label="Find in document">
          <Search size={16} strokeWidth={1.75} />
          <input
            type="text"
            class="find-input"
            placeholder="Find in document…"
            bind:this={findInputEl}
            bind:value={findQuery}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                runFind(e.shiftKey);
              } else if (e.key === "Escape") {
                e.preventDefault();
                findOpen = false;
              }
            }}
          />
          <button
            type="button"
            class="icon-btn"
            onclick={() => runFind(true)}
            aria-label="Previous match"
            data-tooltip
          >
            <ChevronUp size={16} strokeWidth={1.75} />
          </button>
          <button
            type="button"
            class="icon-btn"
            onclick={() => runFind(false)}
            aria-label="Next match"
            data-tooltip
          >
            <ChevronDown size={16} strokeWidth={1.75} />
          </button>
          <button
            type="button"
            class="icon-btn"
            onclick={() => (findOpen = false)}
            aria-label="Close find"
            data-tooltip
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>
      {/if}

      {#if errorMsg}
        <div class="banner" role="alert">
          <span>{errorMsg}</span>
          <button
            type="button"
            class="btn"
            onclick={() => (errorMsg = null)}
          >
            Dismiss
          </button>
        </div>
      {/if}

      {#if fileMissing && doc}
        <div class="banner" role="status">
          <span>File moved or deleted. Open it again to continue reading.</span>
          <button type="button" class="btn" onclick={openFile}>
            Open file
          </button>
        </div>
      {/if}

      {#if !doc}
        {#if projects.length === 0}
          <section class="empty-state" aria-label="Welcome">
            <h1 class="empty-title">See what your agents wrote</h1>
            <p class="empty-copy">
              Add a project folder. New and changed Markdown lands in your Inbox.
            </p>
            <button type="button" class="btn" onclick={addFolder}>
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
      {:else if showDiff && activeDiff}
        <section
          class="diff-view"
          aria-label="Changes since last reviewed"
        >
          <div class="diff-bar">
            <span class="diff-stats">
              <span class="diff-stat-add">+{activeDiff.addedLines}</span>
              <span class="diff-stat-del">-{activeDiff.removedLines}</span>
            </span>

            <div class="diff-nav">
              <span class="diff-hunk-label">
                {activeHunk + 1} / {activeDiff.hunkCount}
              </span>
              <button
                type="button"
                class="icon-btn"
                onclick={() => void jumpHunk(-1)}
                aria-label="Previous change"
                data-tooltip
              >
                <ChevronUp size={16} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                class="icon-btn"
                onclick={() => void jumpHunk(1)}
                aria-label="Next change"
                data-tooltip
              >
                <ChevronDown size={16} strokeWidth={1.75} />
              </button>
              {#if activeIndexedFileId !== null}
                <button
                  type="button"
                  class="btn"
                  onclick={() => void markCurrentReviewed()}
                >
                  Mark reviewed
                </button>
              {/if}
              <button
                type="button"
                class="btn"
                onclick={() => {
                  showDiff = false;
                }}
              >
                Read view
              </button>
            </div>
          </div>

          {#if readerSplitMode && activeDiff.splitRows && activeDiff.splitRows.length > 0}
            <div class="diff-split" role="region" aria-label="Side-by-side changes">
              <div class="diff-split-head">
                <div class="diff-split-col-label">Last reviewed</div>
                <div class="diff-split-col-label">Current</div>
              </div>

              {#each displayedSplitItems as item (item.kind === "collapsed" ? `c-${item.runId}` : `r-${item.idx}`)}
                {#if item.kind === "collapsed"}
                  <button
                    type="button"
                    class="diff-collapse-row"
                    onclick={() => expandDiffRun(item.runId)}
                  >
                    {item.count} unchanged lines
                  </button>
                {:else}
                  <div
                    class={[
                      "diff-split-row",
                      {
                        "hunk-active":
                          item.row.hunkIndex !== null &&
                          item.row.hunkIndex === activeHunk,
                      },
                    ]}
                    data-hunk-start={isFirstRowOfSplitHunk(
                      activeDiff.splitRows,
                      item.idx,
                    )
                      ? item.row.hunkIndex
                      : undefined}
                  >
                    <div
                      class={[
                        "diff-split-cell",
                        "diff-split-left",
                        {
                          "diff-del": item.row.left?.kind === "delete",
                          "diff-empty": !item.row.left,
                        },
                      ]}
                    >
                      {#if item.row.left}
                        <span class="diff-lineno">{item.row.left.lineNo ?? ""}</span>
                        <span class="diff-sign" aria-hidden="true">
                          {item.row.left.kind === "delete" ? "-" : " "}
                        </span>
                        <span class="diff-text">
                          {#if item.row.left.spans.length > 0}
                            {#each item.row.left.spans as span, si (si)}
                              {#if span.changed}<span class="diff-word-del">{span.text}</span>{:else}{span.text}{/if}
                            {/each}
                          {:else}
                            {item.row.left.text}
                          {/if}
                        </span>
                      {/if}
                    </div>

                    <div
                      class={[
                        "diff-split-cell",
                        {
                          "diff-add": item.row.right?.kind === "insert",
                          "diff-empty": !item.row.right,
                        },
                      ]}
                    >
                      {#if item.row.right}
                        <span class="diff-lineno">{item.row.right.lineNo ?? ""}</span>
                        <span class="diff-sign" aria-hidden="true">
                          {item.row.right.kind === "insert" ? "+" : " "}
                        </span>
                        <span class="diff-text">
                          {#if item.row.right.spans.length > 0}
                            {#each item.row.right.spans as span, si (si)}
                              {#if span.changed}<span class="diff-word-add">{span.text}</span>{:else}{span.text}{/if}
                            {/each}
                          {:else}
                            {item.row.right.text}
                          {/if}
                        </span>
                      {/if}
                    </div>
                  </div>
                {/if}
              {/each}
            </div>
          {:else}
            <div class="diff-lines" role="region" aria-label="Diff lines">
              {#each displayedUnifiedItems as item (item.kind === "collapsed" ? `uc-${item.runId}` : `ul-${item.idx}`)}
                {#if item.kind === "collapsed"}
                  <button
                    type="button"
                    class="diff-collapse-row"
                    onclick={() => expandDiffRun(item.runId)}
                  >
                    {item.count} unchanged lines
                  </button>
                {:else}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div
                    class={[
                      "diff-line",
                      {
                        "diff-add": item.row.kind === "insert",
                        "diff-del": item.row.kind === "delete",
                        "hunk-active":
                          item.row.hunkIndex !== null &&
                          item.row.hunkIndex === activeHunk,
                        "diff-selected":
                          selectedDiffRange !== null &&
                          item.idx >= selectedDiffRange.startIdx &&
                          item.idx <= selectedDiffRange.endIdx,
                      },
                    ]}
                    data-hunk-start={isFirstLineOfHunk(activeDiff, item.idx)
                      ? item.row.hunkIndex
                      : undefined}
                    onclick={(e) => handleDiffLineClick(item.idx, e)}
                  >
                    <span class="diff-lineno">
                      {item.row.kind === "delete"
                        ? (item.row.oldLine ?? "")
                        : (item.row.newLine ?? "")}
                    </span>
                    <span class="diff-sign" aria-hidden="true">
                      {item.row.kind === "insert"
                        ? "+"
                        : item.row.kind === "delete"
                          ? "-"
                          : " "}
                    </span>
                    <span class="diff-text">
                      {#if item.row.spans && item.row.spans.length > 0}
                        {#each item.row.spans as span, si (si)}
                          {#if span.changed}<span class={item.row.kind === "delete" ? "diff-word-del" : "diff-word-add"}>{span.text}</span>{:else}{span.text}{/if}
                        {/each}
                      {:else}
                        {item.row.text}
                      {/if}
                    </span>
                  </div>
                {/if}
              {/each}
            </div>
          {/if}
        </section>
      {:else if doc.mode === "plainText"}
        <section
          class="doc-wrap"
          style={`--doc-font-size: ${fontSize}px; --doc-font-family: ${docFontStack}; --doc-max-width: ${lineWidth}ch;`}
          aria-label="Plain text document"
        >
          {#if plainTextTruncated}
            <div class="banner" role="status">
              <span>
                Showing first 256 KB of {(doc.byteLen / (1024 * 1024)).toFixed(1)} MB plain-text file.
              </span>
              <button
                type="button"
                class="btn"
                onclick={() => {
                  showFullPlainText = true;
                }}
              >
                Show full file
              </button>
            </div>
          {/if}
          <pre class="plain-text">{displayedPlainText}</pre>
        </section>
      {:else}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <article
          class="doc-body"
          style={`--doc-font-size: ${fontSize}px; --doc-font-family: ${docFontStack}; --doc-max-width: ${lineWidth}ch;`}
          bind:this={docArticleEl}
          onclick={handleDocumentClick}
        >
          {#key docRenderKey}
            <!-- Sanitized in Rust via comrak (unsafe = false) + ammonia strict allowlist -->
            {@html doc.html}
          {/key}
        </article>
      {/if}

      {#if doc && activeIndexedFileId !== null && (showComments || commentDraft !== null)}
        <section
          class="comments-panel"
          style={`--doc-max-width: ${lineWidth}ch;`}
          aria-label="Review comments"
          bind:this={commentsSectionEl}
        >
          <div class="comments-header">
            <span class="comments-title">
              Comments{#if openCommentCount > 0} ({openCommentCount}){/if}
            </span>
            <div class="comments-header-actions">
              {#if openCommentCount > 0}
                <button
                  type="button"
                  class="btn btn-inline"
                  onclick={() => void copyCommentsForAgent()}
                >
                  {#if copiedFeedback}
                    <Check size={16} strokeWidth={1.75} />
                    <span>Copied</span>
                  {:else}
                    <Copy size={16} strokeWidth={1.75} />
                    <span>Copy for agent</span>
                  {/if}
                </button>
              {/if}
              <button
                type="button"
                class="icon-btn"
                onclick={() => {
                  showComments = false;
                  commentDraft = null;
                }}
                aria-label="Close comments"
                data-tooltip
              >
                <X size={16} strokeWidth={1.75} />
              </button>
            </div>
          </div>

          {#if commentDraft}
            <div class="comment-composer">
              <blockquote class="comment-quote">{commentDraft.quote}</blockquote>
              <textarea
                class="comment-input"
                rows="3"
                placeholder="Write feedback for the agent (⌘Enter to save)…"
                bind:this={commentTextareaEl}
                bind:value={commentDraft.body}
                onkeydown={(e) => {
                  if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                    e.preventDefault();
                    void submitComment();
                  }
                }}
              ></textarea>
              <div class="composer-actions">
                <button
                  type="button"
                  class="btn"
                  onclick={() => (commentDraft = null)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  class="btn"
                  disabled={!commentDraft.body.trim()}
                  onclick={() => void submitComment()}
                >
                  Save comment
                </button>
              </div>
            </div>
          {/if}

          {#if comments.length === 0 && !commentDraft}
            <p class="muted-text">
              Select text or diff lines and press c to add a comment.
            </p>
          {:else}
            <div class="comments-list">
              {#each comments as comment (comment.id)}
                <div
                  class={[
                    "comment-card",
                    { resolved: comment.status === "resolved" },
                  ]}
                >
                  <div class="comment-card-top">
                    <span class="comment-meta">
                      {formatCommentLocation(comment)}
                      {#if comment.status === "outdated"}
                        <span class="comment-tag">Outdated</span>
                      {:else if comment.status === "resolved"}
                        <span class="comment-tag">Resolved</span>
                      {/if}
                    </span>
                    <div class="comment-card-actions">
                      <button
                        type="button"
                        class="icon-btn"
                        onclick={() => void toggleCommentResolved(comment)}
                        aria-label={comment.status === "resolved"
                          ? "Reopen comment"
                          : "Resolve comment"}
                        data-tooltip
                      >
                        {#if comment.status === "resolved"}
                          <RotateCcw size={16} strokeWidth={1.75} />
                        {:else}
                          <Check size={16} strokeWidth={1.75} />
                        {/if}
                      </button>
                      <button
                        type="button"
                        class="icon-btn"
                        onclick={() => void removeComment(comment.id)}
                        aria-label="Delete comment"
                        data-tooltip
                      >
                        <Trash2 size={16} strokeWidth={1.75} />
                      </button>
                    </div>
                  </div>
                  <blockquote class="comment-quote">{comment.quote}</blockquote>
                  <p class="comment-body">{comment.body}</p>
                </div>
              {/each}
            </div>
          {/if}
        </section>
      {/if}
    </div>
    {/if}
  </main>
</div>

{#if compareOpen}
  <div class="compare-shell">
    <header class="compare-topbar" data-tauri-drag-region>
      <div class="compare-topbar-title" data-tauri-drag-region>
        <History size={16} strokeWidth={1.75} />
        <span class="reader-filename">{compareFileName}</span>
        <span class="reader-path">Version history</span>
      </div>
      <div class="reader-actions">
        <button
          type="button"
          class="btn"
          onclick={closeCompareView}
        >
          Back
        </button>
      </div>
    </header>

    {#if compareBanner}
      <div class="compare-banner-strip" role="status">
        <span>{compareBanner}</span>
        <button
          type="button"
          class="btn"
          onclick={() => (compareBanner = null)}
        >
          Dismiss
        </button>
      </div>
    {/if}

    <div class="compare-body-wrap">
      <CompareView
        fileName={compareFileName}
        fileMissing={compareHistory?.fileMissing ?? false}
        likelyRenamed={compareHistory?.likelyRenamed ?? false}
        historyHealthy={compareHistory?.historyHealthy ?? historyStatus.healthy}
        historyEnabled={compareHistory?.historyEnabled ?? historyStatus.enabled}
        historyError={compareHistory?.errorMessage ?? historyStatus.errorMessage}
        versions={compareHistory?.versions ?? []}
        payload={comparePayload}
        loading={compareLoading}
        onSelectVersions={(ids) => {
          void selectCompareVersions(ids);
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
  </div>
{/if}

{#if pendingDiscardAction !== null}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) pendingDiscardAction = null;
    }}
  >
    <div
      class="link-dialog"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="unsaved-dialog-title"
    >
      <h2 id="unsaved-dialog-title" class="sheet-title">Unsaved changes</h2>
      <p class="dialog-copy">
        Your edits to {editorFileName} have not been saved yet.
      </p>
      <div class="dialog-actions">
        <button
          type="button"
          class="btn"
          bind:this={discardCancelBtnEl}
          onclick={() => (pendingDiscardAction = null)}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn btn-danger"
          onclick={() => {
            const action = pendingDiscardAction;
            pendingDiscardAction = null;
            action?.();
          }}
        >
          Discard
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
      <h2 id="recreate-dialog-title" class="sheet-title">Recreate deleted file?</h2>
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
              void handleCompareRestore(target.versionId, target.expectedHash, true);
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
          placeholder="Search files, contents, or commands…"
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
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) settingsOpen = false;
    }}
  >
    <div
      class="settings-sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-title"
    >
      <div class="sheet-header">
        <h2 id="settings-title" class="sheet-title">Settings</h2>
        <button
          type="button"
          class="icon-btn"
          onclick={() => (settingsOpen = false)}
          aria-label="Close settings"
          data-tooltip
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </div>

      <div class="sheet-body">
        <section class="settings-section">
          <div class="settings-heading-row">
            <h3 class="settings-heading">Appearance</h3>
            <button type="button" class="btn" onclick={resetAppearance}>
              Reset appearance
            </button>
          </div>

          <div class="settings-row">
            <span>Theme</span>
            <div class="segmented" role="group" aria-label="Theme">
              <button
                type="button"
                class={["seg-opt", { active: theme === "system" }]}
                onclick={() => setTheme("system")}
              >
                System
              </button>
              <button
                type="button"
                class={["seg-opt", { active: theme === "light" }]}
                onclick={() => setTheme("light")}
              >
                Light
              </button>
              <button
                type="button"
                class={["seg-opt", { active: theme === "dark" }]}
                onclick={() => setTheme("dark")}
              >
                Dark
              </button>
            </div>
          </div>

          <div class="settings-row">
            <span>Surface</span>
            <div class="segmented" role="group" aria-label="Surface">
              <button
                type="button"
                class={["seg-opt", { active: effectiveSurface === "solid" }]}
                disabled={reduceTransparency}
                onclick={() => setSurface("solid")}
              >
                Solid
              </button>
              <button
                type="button"
                class={[
                  "seg-opt",
                  { active: effectiveSurface === "translucent" },
                ]}
                disabled={reduceTransparency}
                onclick={() => setSurface("translucent")}
              >
                Translucent
              </button>
            </div>
          </div>

          {#if reduceTransparency}
            <p class="muted-text">
              Surface is forced to Solid because macOS Reduce transparency is enabled in System Settings.
            </p>
          {/if}

          <div class={["settings-row", { disabled: surfaceControlsDisabled }]}>
            <span>Translucent area</span>
            <div class="segmented" role="group" aria-label="Translucent area">
              <button
                type="button"
                class={["seg-opt", { active: translucentArea === "full" }]}
                disabled={surfaceControlsDisabled}
                onclick={() => setTranslucentArea("full")}
              >
                Full app
              </button>
              <button
                type="button"
                class={["seg-opt", { active: translucentArea === "sidebars" }]}
                disabled={surfaceControlsDisabled}
                onclick={() => setTranslucentArea("sidebars")}
              >
                Sidebars only
              </button>
              <button
                type="button"
                class={["seg-opt", { active: translucentArea === "document" }]}
                disabled={surfaceControlsDisabled}
                onclick={() => setTranslucentArea("document")}
              >
                Document only
              </button>
            </div>
          </div>

          {#if blurAvailable}
            <div class={["settings-row", { disabled: surfaceControlsDisabled }]}>
              <label for="blur-slider">Blur</label>
              <div class="slider-control">
                <input
                  id="blur-slider"
                  type="range"
                  min={MIN_BLUR_RADIUS}
                  max={MAX_BLUR_RADIUS}
                  step="1"
                  value={blurRadius}
                  disabled={surfaceControlsDisabled}
                  oninput={(e) =>
                    setBlurRadius(
                      Number((e.currentTarget as HTMLInputElement).value),
                    )}
                />
                <span class="slider-value">{blurRadius}</span>
              </div>
            </div>
          {/if}

          <div class={["settings-row", { disabled: surfaceControlsDisabled }]}>
            <label for="opacity-slider">Background opacity</label>
            <div class="slider-control">
              <input
                id="opacity-slider"
                type="range"
                min={MIN_BG_OPACITY}
                max={MAX_BG_OPACITY}
                step="1"
                value={bgOpacity}
                disabled={surfaceControlsDisabled}
                oninput={(e) =>
                  setBgOpacity(
                    Number((e.currentTarget as HTMLInputElement).value),
                  )}
              />
              <span class="slider-value">{bgOpacity}%</span>
            </div>
          </div>
        </section>

        <section class="settings-section">
          <h3 class="settings-heading">Reading</h3>

          <div class="settings-row">
            <span>Font</span>
            <div class="segmented" role="group" aria-label="Document font">
              <button
                type="button"
                class={["seg-opt", { active: docFont === "serif" }]}
                onclick={() => setDocFont("serif")}
              >
                Serif
              </button>
              <button
                type="button"
                class={["seg-opt", { active: docFont === "sans" }]}
                onclick={() => setDocFont("sans")}
              >
                Sans
              </button>
            </div>
          </div>

          <div class="settings-row">
            <span>Text size</span>
            <div class="stepper">
              <button
                type="button"
                class="icon-btn"
                onclick={() => setFontSize(fontSize - 1)}
                disabled={fontSize <= MIN_FONT_SIZE}
                aria-label="Decrease text size"
                data-tooltip
              >
                <Minus size={16} strokeWidth={1.75} />
              </button>
              <span class="stepper-value">{fontSize}px</span>
              <button
                type="button"
                class="icon-btn"
                onclick={() => setFontSize(fontSize + 1)}
                disabled={fontSize >= MAX_FONT_SIZE}
                aria-label="Increase text size"
                data-tooltip
              >
                <Plus size={16} strokeWidth={1.75} />
              </button>
            </div>
          </div>

          <div class="settings-row">
            <span>Line width</span>
            <div class="segmented" role="group" aria-label="Line width">
              <button
                type="button"
                class={["seg-opt", { active: lineWidth === 60 }]}
                onclick={() => setLineWidth(60)}
              >
                60ch
              </button>
              <button
                type="button"
                class={["seg-opt", { active: lineWidth === 72 }]}
                onclick={() => setLineWidth(72)}
              >
                72ch
              </button>
              <button
                type="button"
                class={["seg-opt", { active: lineWidth === 84 }]}
                onclick={() => setLineWidth(84)}
              >
                84ch
              </button>
            </div>
          </div>
        </section>

        <section class="settings-section">
          <div class="settings-heading-row">
            <h3 class="settings-heading">Folders</h3>
            <div class="folder-add-actions">
              {#if hasClaudePlans && !claudePlansAdded}
                <button type="button" class="btn" onclick={addClaudePlans}>
                  Watch ~/.claude/plans
                </button>
              {/if}
              <button type="button" class="btn" onclick={addFolder}>
                Add folder
              </button>
            </div>
          </div>

          {#if projects.length === 0}
            <p class="muted-text">No watched folders yet.</p>
          {:else}
            <div class="folder-list">
              {#each projects as project (project.id)}
                <div class="folder-item">
                  <span class="folder-item-label">
                    <Folder size={16} strokeWidth={1.75} />
                    <span class="truncate">{project.name}</span>
                    {#if project.muted}
                      <span class="muted-text">Muted</span>
                    {/if}
                  </span>
                  <div class="folder-item-actions">
                    <button
                      type="button"
                      class="icon-btn"
                      onclick={() => toggleMute(project)}
                      aria-label={project.muted
                        ? "Unmute folder"
                        : "Mute folder"}
                      data-tooltip
                    >
                      {#if project.muted}
                        <BellOff size={16} strokeWidth={1.75} />
                      {:else}
                        <Bell size={16} strokeWidth={1.75} />
                      {/if}
                    </button>
                    <button
                      type="button"
                      class="icon-btn"
                      onclick={() => removeProject(project)}
                      aria-label="Remove folder"
                      data-tooltip
                    >
                      <X size={16} strokeWidth={1.75} />
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </section>

        <section class="settings-section">
          <h3 class="settings-heading">History</h3>

          {#if !historyStatus.healthy}
            <div class="history-alert" role="alert">
              <TriangleAlert size={16} strokeWidth={1.75} />
              <span>
                {historyStatus.errorMessage ??
                  "Version history is paused because its database could not be opened. Reading and editing still work."}
              </span>
            </div>
          {/if}

          <div class="settings-row">
            <span>Keep version history</span>
            <div class="segmented" role="group" aria-label="Keep version history">
              <button
                type="button"
                class={["seg-opt", { active: historyStatus.enabled }]}
                disabled={historyBusy || !historyStatus.healthy}
                onclick={() => void toggleHistoryEnabled(true)}
              >
                On
              </button>
              <button
                type="button"
                class={["seg-opt", { active: !historyStatus.enabled }]}
                disabled={historyBusy || !historyStatus.healthy}
                onclick={() => void toggleHistoryEnabled(false)}
              >
                Off
              </button>
            </div>
          </div>

          <div class="settings-row">
            <span class="muted-text">
              {historyStatus.totalVersions} versions · {formatBytes(historyStatus.totalBytes)} compressed
            </span>
            <button
              type="button"
              class="btn btn-danger"
              disabled={historyBusy || !historyStatus.healthy || historyStatus.totalVersions === 0}
              onclick={() => void openDeleteAllHistoryConfirm()}
            >
              Delete all history
            </button>
          </div>

          <p class="muted-text">
            Changes made while the app is closed appear as one version at next launch.
          </p>
        </section>

        <section class="settings-section">
          <h3 class="settings-heading">Editor</h3>
          <div class="settings-row">
            <span>Open in editor</span>
            <select
              class="editor-select"
              aria-label="Editor application"
              value={editorCommand}
              onchange={(e) =>
                setEditor((e.currentTarget as HTMLSelectElement).value)}
            >
              {#each EDITORS as ed (ed.id)}
                <option value={ed.id}>{ed.label}</option>
              {/each}
            </select>
          </div>
        </section>
      </div>
    </div>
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
        <button type="button" class="btn" onclick={confirmOpenLink}>
          Open link
        </button>
      </div>
    </div>
  </div>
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
    --ui-font: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
    --mono-font: ui-monospace, Menlo, monospace;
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

  .editor-host-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .editor-notice-strip,
  .compare-banner-strip {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    color: var(--text);
    font-size: 13px;
  }

  .compare-shell {
    height: 100vh;
    width: 100vw;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--reader);
  }

  .compare-topbar {
    height: 52px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 16px 0 84px;
    background: var(--sidebar);
    border-bottom: 1px solid var(--line);
  }

  .compare-topbar-title {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .compare-body-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .history-alert {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 12px;
    background: var(--diff-del);
    border: 1px solid var(--line);
    border-radius: 6px;
    font-size: 12px;
    color: var(--text);
  }

  .btn-danger:not(:disabled) {
    background: var(--diff-del);
    color: var(--text);
  }

  .workspace.resizing {
    cursor: col-resize;
    user-select: none;
  }

  /* Column 1: Sidebar */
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

  /* Column 2: File list */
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

  /* Column 3: Reader */
  .col-reader {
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

  /* Single 1px column divider with comfortable drag hit zone */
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

  /* Shared 52px top row across all three columns */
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

  .reader-top {
    justify-content: space-between;
    padding: 0 16px;
  }

  .reader-title-group {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
    flex: 1;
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

  .reader-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .guide-launch-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 500;
    height: 28px;
    padding: 0 8px 0 4px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .guide-launch-btn:hover {
    background: var(--list);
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

  /* Sidebar content */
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
    gap: 4px;
  }

  .sidebar-row {
    appearance: none;
    height: 28px;
    width: 100%;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 0 8px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    flex-shrink: 0;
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
    display: flex;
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
    border-top: 1px solid var(--line);
    padding: 8px;
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .footer-add {
    flex: 1;
    width: auto;
  }

  /* Buttons and controls */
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
    flex-shrink: 0;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
    color: var(--text);
  }

  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .icon-btn-active {
    background: var(--selected);
    color: var(--text);
  }

  /* Diff view (always opaque) */
  .diff-view {
    width: 100%;
    margin: 0 auto;
    padding: 12px;
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    background: var(--reader);
  }

  .diff-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
  }

  .diff-stats {
    display: flex;
    align-items: center;
    gap: 8px;
    font-family: var(--mono-font);
    font-size: 12px;
  }

  .diff-stat-add,
  .diff-stat-del {
    padding: 2px 8px;
    border-radius: 4px;
    color: var(--text);
  }

  .diff-stat-add {
    background: var(--diff-add);
  }

  .diff-stat-del {
    background: var(--diff-del);
  }

  .diff-nav {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .diff-hunk-label {
    font-size: 12px;
    color: var(--muted);
    padding: 0 8px;
    font-family: var(--mono-font);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .diff-split,
  .diff-lines {
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
    font-family: var(--mono-font);
    font-size: 12.5px;
    line-height: 1.55;
    background: var(--reader);
  }

  .diff-split-head {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    background: var(--list);
    border-bottom: 1px solid var(--line);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }

  .diff-split-col-label {
    padding: 6px 12px;
  }

  .diff-split-col-label:first-child {
    border-right: 1px solid var(--line);
  }

  .diff-split-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    border-left: 2px solid transparent;
  }

  .diff-split-row.hunk-active {
    border-left-color: var(--accent);
  }

  .diff-split-cell {
    display: flex;
    align-items: stretch;
    padding: 0 10px 0 6px;
    gap: 6px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    min-width: 0;
  }

  .diff-split-left {
    border-right: 1px solid var(--line);
  }

  .diff-empty {
    background: var(--list);
  }

  .diff-collapse-row {
    appearance: none;
    width: 100%;
    border: 0;
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    background: var(--list);
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    padding: 6px 12px;
    text-align: center;
    cursor: pointer;
  }

  .diff-collapse-row:hover {
    background: var(--selected);
    color: var(--text);
  }

  .diff-word-add {
    background: var(--diff-add-word);
    border-radius: 2px;
  }

  .diff-word-del {
    background: var(--diff-del-word);
    border-radius: 2px;
  }

  .diff-line {
    display: flex;
    align-items: stretch;
    padding: 0 12px 0 8px;
    gap: 8px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    border-left: 2px solid transparent;
  }

  .diff-add {
    background: var(--diff-add);
  }

  .diff-del {
    background: var(--diff-del);
  }

  .diff-line.hunk-active {
    border-left-color: var(--accent);
  }

  .diff-line.diff-selected {
    background: var(--selected);
  }

  /* Review comments panel (Phase 7) */
  .comments-panel {
    max-width: var(--doc-max-width, 72ch);
    margin: 32px auto 0;
    padding-top: 16px;
    border-top: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .comments-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .comments-title {
    font-size: 13px;
    font-weight: 600;
  }

  .comments-header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .btn-inline {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .comment-composer,
  .comment-card {
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .comment-card.resolved {
    opacity: 0.6;
  }

  .comment-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .comment-meta {
    font-size: 12px;
    color: var(--muted);
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .comment-tag {
    font-size: 11px;
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
    color: var(--muted);
  }

  .comment-card-actions,
  .composer-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  .comment-quote {
    margin: 0;
    padding: 4px 12px;
    border-left: 2px solid var(--line);
    font-family: var(--mono-font);
    font-size: 12px;
    line-height: 1.5;
    color: var(--muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .comment-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .comment-input {
    width: 100%;
    resize: vertical;
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.5;
    color: var(--text);
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 8px 12px;
  }

  .comments-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  /* Find bar and Cmd+K palette (Phase 8) */
  .find-bar {
    max-width: var(--doc-max-width, 72ch);
    margin: 0 auto 16px;
    padding: 4px 8px 4px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
  }

  .find-input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 4px 0;
    outline: none;
  }

  .palette-backdrop {
    align-items: flex-start;
    padding-top: 12vh;
  }

  .palette-sheet {
    width: 100%;
    max-width: 560px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    max-height: 64vh;
  }

  .palette-input-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }

  .palette-input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 14px;
    outline: none;
  }

  .palette-results {
    padding: 8px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .palette-empty {
    margin: 0;
    padding: 16px;
    text-align: center;
    color: var(--muted);
    font-size: 13px;
  }

  .palette-item {
    appearance: none;
    width: 100%;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 8px 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
    cursor: pointer;
  }

  .palette-item.selected {
    background: var(--selected);
  }

  .palette-item-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .palette-item-title {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .palette-item-path {
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .palette-item-snippet {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .palette-item-hint {
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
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

  .diff-lineno {
    width: 36px;
    flex-shrink: 0;
    text-align: right;
    color: var(--muted);
    user-select: none;
    font-size: 12px;
  }

  .diff-sign {
    width: 12px;
    flex-shrink: 0;
    text-align: center;
    user-select: none;
    color: var(--text);
    font-weight: 600;
  }

  .diff-text {
    flex: 1;
    min-width: 0;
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

  /* Text size popover (8px radius menu) */
  .text-menu-wrap {
    position: relative;
  }

  .text-popover {
    position: absolute;
    top: 32px;
    right: 0;
    z-index: 30;
    width: 240px;
    padding: 12px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 8px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .popover-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .popover-label {
    font-size: 12px;
    color: var(--muted);
  }

  .stepper {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 0 4px;
  }

  .stepper-value {
    min-width: 36px;
    text-align: center;
    font-size: 12px;
    color: var(--text);
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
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

  /* Empty / list states */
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

  /* Reader scrolling area */
  .reader-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 32px 24px;
  }

  .banner {
    max-width: 72ch;
    margin: 0 auto 16px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13px;
  }

  .empty-state {
    max-width: 400px;
    margin: 32px auto;
    padding: 32px 16px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
  }

  .empty-title {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    line-height: 1.3;
    color: var(--text);
  }

  .empty-copy {
    margin: 0;
    font-size: 14px;
    line-height: 1.5;
    color: var(--muted);
  }

  .doc-wrap,
  .doc-body {
    max-width: var(--doc-max-width, 72ch);
    margin: 0 auto;
  }

  .plain-text {
    margin: 0;
    padding: 16px;
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    font-family: var(--mono-font);
    font-size: 13px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .doc-body {
    font-family: var(--doc-font-family, Charter, ui-serif, Georgia, serif);
    font-size: var(--doc-font-size, 17px);
    line-height: 1.6;
    color: var(--text);
    overflow-wrap: break-word;
  }

  .doc-body :global(h1),
  .doc-body :global(h2),
  .doc-body :global(h3),
  .doc-body :global(h4),
  .doc-body :global(h5),
  .doc-body :global(h6) {
    font-family: var(--ui-font);
    font-weight: 600;
    line-height: 1.3;
    margin: 24px 0 12px;
  }

  .doc-body :global(h1) {
    font-size: 1.7em;
    margin-top: 0;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--line);
  }

  .doc-body :global(h2) {
    font-size: 1.35em;
  }

  .doc-body :global(h3) {
    font-size: 1.15em;
  }

  .doc-body :global(p),
  .doc-body :global(ul),
  .doc-body :global(ol),
  .doc-body :global(blockquote),
  .doc-body :global(pre),
  .doc-body :global(table) {
    margin: 0 0 16px;
  }

  .doc-body :global(ul:has(> li > input[type="checkbox"])) {
    list-style: none;
    padding-left: 0;
  }

  .doc-body :global(li:has(> input[type="checkbox"])) {
    position: relative;
    padding-left: 24px;
    margin-bottom: 4px;
  }

  .doc-body :global(input[type="checkbox"]) {
    position: absolute;
    left: 0;
    top: 4px;
    margin: 0;
  }

  .doc-body :global(a) {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .doc-body :global(blockquote) {
    margin-left: 0;
    padding: 4px 0 4px 16px;
    border-left: 2px solid var(--line);
    color: var(--muted);
  }

  .doc-body :global(code) {
    font-family: var(--mono-font);
    font-size: 0.85em;
    background: var(--list);
    border: 1px solid var(--line);
    padding: 0 4px;
    border-radius: 4px;
  }

  .doc-body :global(pre) {
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 12px 16px;
    overflow-x: auto;
    line-height: 1.5;
  }

  .doc-body :global(pre code) {
    background: transparent;
    border: 0;
    padding: 0;
    font-size: 0.85em;
  }

  .doc-body :global(table) {
    width: 100%;
    border-collapse: collapse;
    font-family: var(--ui-font);
    font-size: 13px;
  }

  .doc-body :global(th),
  .doc-body :global(td) {
    text-align: left;
    padding: 8px 12px;
    border: 1px solid var(--line);
  }

  .doc-body :global(th) {
    background: var(--list);
    font-weight: 600;
  }

  .doc-body :global(hr) {
    border: 0;
    border-top: 1px solid var(--line);
    margin: 24px 0;
  }

  .doc-body :global(.doc-image) {
    display: block;
    max-width: 100%;
    height: auto;
    margin: 16px 0;
    border: 1px solid var(--line);
    border-radius: 6px;
  }

  .doc-body :global(.local-image-slot),
  .doc-body :global(.local-image-missing) {
    color: var(--muted);
    font-family: var(--mono-font);
    font-size: 12px;
  }

  .doc-body :global(.diagram-block) {
    margin: 16px 0;
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    overflow-x: auto;
  }

  .doc-body :global(.diagram-error) {
    margin: 16px 0;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
  }

  .doc-body :global(.diagram-error-note) {
    font-family: var(--ui-font);
    font-size: 12px;
    color: var(--muted);
    margin: 0 0 8px;
  }

  .doc-body :global(.diagram-error pre) {
    margin: 0;
  }

  /* Quiet highlight.js palette */
  .doc-body :global(.hljs-keyword),
  .doc-body :global(.hljs-selector-tag),
  .doc-body :global(.hljs-literal) {
    font-weight: 600;
  }

  .doc-body :global(.hljs-comment),
  .doc-body :global(.hljs-quote) {
    color: var(--muted);
    font-style: italic;
  }

  .doc-body :global(.hljs-string),
  .doc-body :global(.hljs-attr),
  .doc-body :global(.hljs-number),
  .doc-body :global(.hljs-title),
  .doc-body :global(.hljs-type) {
    color: var(--text);
  }

  /* Drag-and-drop overlay */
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

  /* Settings sheet (10px radius) and link confirmation dialog */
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

  .settings-sheet {
    width: 100%;
    max-width: 520px;
    max-height: calc(100vh - 48px);
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 10px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .sheet-header {
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .sheet-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .sheet-body {
    padding: 16px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }

  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .settings-heading-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .settings-heading {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .settings-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 28px;
  }

  .settings-row.disabled {
    color: var(--muted);
  }

  .slider-control {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .slider-control input[type="range"] {
    width: 140px;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .slider-control input[type="range"]:disabled {
    cursor: not-allowed;
  }

  .slider-value {
    width: 36px;
    text-align: right;
    font-family: var(--mono-font);
    font-size: 12px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .folder-add-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .folder-list {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }

  .folder-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px 4px 12px;
    min-height: 32px;
  }

  .folder-item + .folder-item {
    border-top: 1px solid var(--line);
  }

  .folder-item-label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .folder-item-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .editor-select {
    font-family: var(--ui-font);
    font-size: 13px;
    color: var(--text);
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
    cursor: pointer;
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

  .dialog-copy {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }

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
    color: var(--text);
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
