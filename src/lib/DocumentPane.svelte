<script lang="ts">
  import { tick, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Copy from "@lucide/svelte/icons/copy";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import History from "@lucide/svelte/icons/history";
  import ListTree from "@lucide/svelte/icons/list-tree";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import Minus from "@lucide/svelte/icons/minus";
  import MoreHorizontal from "@lucide/svelte/icons/more-horizontal";
  import Pencil from "@lucide/svelte/icons/pencil";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Share from "@lucide/svelte/icons/share";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import SquarePen from "@lucide/svelte/icons/square-pen";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import EditorPane from "$lib/EditorPane.svelte";
  import ReviewActionBar from "$lib/ReviewActionBar.svelte";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import type {
    CommentRow,
    DocumentDiff,
    DocumentPaneState,
    LineWidth,
    SectionChangeKind,
    SplitDiffRow,
  } from "$lib/types";

  const DIFF_CONTEXT_LINES = 2;
  const DIFF_COLLAPSE_MIN_RUN = 6;
  const SPLIT_DIFF_BREAKPOINT = 720;
  const MAX_PLAIN_TEXT_PREVIEW = 262_144;

  export interface Props {
    pane: DocumentPaneState;
    isFocused?: boolean;
    isMinimized?: boolean;
    isMaximized?: boolean;
    isHiddenByMax?: boolean;
    stripRootEl?: HTMLElement | null;
    fontSize?: number;
    docFontStack?: string;
    lineWidth?: LineWidth;
    docLineHeight?: number;
    paragraphSpacing?: number;
    codeWordWrap?: boolean;
    preferredDiffMode?: "auto" | "lines" | "split" | "sections";
    editorTabSize?: 2 | 4;
    editorWordWrap?: boolean;
    historyBackupAvailable?: boolean;
    docRenderKey?: number;
    copiedFeedback?: boolean;
    translucent?: boolean;
    vimMode?: boolean;
    showStatsFooter?: boolean;
    expandFrontMatter?: boolean;
    interactiveCheckboxes?: boolean;
    showProvenanceBar?: boolean;
    onToggleReality?: (paneId: string) => void;
    onRefreshReality?: (paneId: string) => void;
    onJumpToSourceLine?: (paneId: string, line: number) => void;
    onJumpLineConsumed?: (paneId: string) => void;
    onSetDiffViewMode?: (paneId: string, mode: "lines" | "split" | "sections") => void;
    onRevertHunk?: (paneId: string, hunkIndex: number, confirmNoBackup: boolean) => void;
    onSubmitReview?: (
      paneId: string,
      decision: "approved" | "changes_requested" | "dismissed",
      note: string | null,
    ) => void;
    onDragPointerDown?: (event: PointerEvent) => void;
    onDragPointerMove?: (event: PointerEvent) => void;
    onDragPointerUp?: (event: PointerEvent) => void;
    onDragPointerCancel?: (event: PointerEvent) => void;
    onDragKeyDown?: (event: KeyboardEvent) => void;
    onFocus?: (paneId: string) => void;
    onBack?: (paneId: string) => void;
    onForward?: (paneId: string) => void;
    onToggleDiff?: (paneId: string) => void;
    onToggleEdit?: (paneId: string) => void;
    onToggleOutline?: (paneId: string) => void;
    onOpenHistory?: (paneId: string) => void;
    onInternalLinkClick?: (
      paneId: string,
      target: string,
      anchor: string | null,
      newPane: boolean,
    ) => void;
    onOpenExternal?: (paneId: string) => void;
    onShare?: (paneId: string, event: MouseEvent) => void;
    onToggleCheckbox?: (paneId: string, taskIndex: number) => void;
    onToggleMaximize?: (paneId: string) => void;
    onMinimize?: (paneId: string) => void;
    onClose?: (paneId: string) => void;
    onToolbarContextMenu?: (paneId: string, event: MouseEvent) => void;
    onBodyContextMenu?: (paneId: string, event: MouseEvent) => void;
    onScrollTopChange?: (paneId: string, scrollTop: number) => void;
    onBecameVisible?: (indexedFileId: number) => void;
    onDismissError?: (paneId: string) => void;
    onOpenFile?: (paneId: string) => void;
    onJumpHunk?: (paneId: string, delta: 1 | -1) => void;
    onExpandDiffRun?: (paneId: string, runId: number) => void;
    onDiffLineClick?: (paneId: string, idx: number, event: MouseEvent) => void;
    onMarkReviewed?: (paneId: string) => void;
    onDocumentClick?: (event: MouseEvent) => void;
    onEnhanceRendered?: (articleEl: HTMLElement, pane: DocumentPaneState) => void;
    onEditorDirtyChange?: (paneId: string, dirty: boolean) => void;
    onEditorContentChange?: (paneId: string, content: string) => void;
    onEditorSave?: (paneId: string, content: string, expectedHash: string) => void;
    onEditorTakeTheirs?: (paneId: string) => void;
    onEditorCompareConflict?: (paneId: string) => void;
    onEditorTogglePreview?: (paneId: string) => void;
    onEditorClose?: (paneId: string) => void;
    onEditorPreviewClick?: (event: MouseEvent) => void;
    onDismissEditorNotice?: (paneId: string) => void;
    onCloseComments?: (paneId: string) => void;
    onCopyComments?: (paneId: string) => void;
    onCommentDraftChange?: (paneId: string, body: string) => void;
    onCancelCommentDraft?: (paneId: string) => void;
    onSubmitComment?: (paneId: string) => void;
    onToggleCommentResolved?: (paneId: string, comment: CommentRow) => void;
    onDeleteComment?: (paneId: string, commentId: number) => void;
  }

  let {
    pane,
    isFocused = false,
    isMinimized = false,
    isMaximized = false,
    isHiddenByMax = false,
    stripRootEl = null,
    fontSize = 17,
    docFontStack = "Charter, ui-serif, Georgia, serif",
    lineWidth = 72,
    docLineHeight = 1.6,
    paragraphSpacing = 16,
    codeWordWrap = true,
    preferredDiffMode = "auto",
    editorTabSize = 2,
    editorWordWrap = true,
    historyBackupAvailable = true,
    docRenderKey = 0,
    copiedFeedback = false,
    translucent = false,
    vimMode = false,
    showStatsFooter = true,
    expandFrontMatter = false,
    interactiveCheckboxes = true,
    showProvenanceBar = true,
    onToggleReality,
    onRefreshReality,
    onJumpToSourceLine,
    onJumpLineConsumed,
    onSetDiffViewMode,
    onRevertHunk,
    onSubmitReview,
    onDragPointerDown,
    onDragPointerMove,
    onDragPointerUp,
    onDragPointerCancel,
    onDragKeyDown,
    onFocus,
    onBack,
    onForward,
    onToggleDiff,
    onToggleEdit,
    onToggleOutline,
    onOpenHistory,
    onInternalLinkClick,
    onOpenExternal,
    onShare,
    onToggleCheckbox,
    onToggleMaximize,
    onMinimize,
    onClose,
    onToolbarContextMenu,
    onBodyContextMenu,
    onScrollTopChange,
    onBecameVisible,
    onDismissError,
    onOpenFile,
    onJumpHunk,
    onExpandDiffRun,
    onDiffLineClick,
    onMarkReviewed,
    onDocumentClick,
    onEnhanceRendered,
    onEditorDirtyChange,
    onEditorContentChange,
    onEditorSave,
    onEditorTakeTheirs,
    onEditorCompareConflict,
    onEditorTogglePreview,
    onEditorClose,
    onEditorPreviewClick,
    onDismissEditorNotice,
    onCloseComments,
    onCopyComments,
    onCommentDraftChange,
    onCancelCommentDraft,
    onSubmitComment,
    onToggleCommentResolved,
    onDeleteComment,
  }: Props = $props();

  let paneEl = $state<HTMLElement | null>(null);
  let contentRowEl = $state<HTMLDivElement | null>(null);
  let bodyEl = $state<HTMLDivElement | null>(null);
  let articleEl = $state<HTMLElement | null>(null);
  let paneWidth = $state(0);
  let contentRowWidth = $state(0);
  let activeHeadingIdx = $state(0);
  let isIntersecting = $state(false);
  let showFullPlainText = $state(false);
  let provExpanded = $state(false);
  let pendingRevertHunkIdx = $state<number | null>(null);
  let expandedSectionIds = $state<Set<number>>(new Set());
  let toolbarMenuOpen = $state(false);
  let toolbarMenuWrapEl = $state<HTMLDivElement | null>(null);
  let toolbarMenuEl = $state<HTMLDivElement | null>(null);
  let toolbarMoreBtnEl = $state<HTMLButtonElement | null>(null);

  let lastPlainDocKey = "";
  let lastRestoredIdentity = "";
  let lastTrackedFontSize: number | null = null;
  let fontScrollRafId: number | null = null;
  let restoringScroll = false;
  let restoreToken = 0;
  let restoreRafId: number | null = null;
  let lastNotifiedVisibleKey = "";

  let isEditing = $derived(
    pane.editMode && pane.editorSource !== null && pane.indexedFileId !== null,
  );
  let displayName = $derived(
    formatDisplayFileName(
      pane.fileName || pane.document?.fileName || pane.relPath || "Untitled",
      pane.relPath,
      pane.projectName,
    ),
  );
  let pathTooltip = $derived(
    pane.relPath
      ? pane.projectName
        ? `${pane.projectName} / ${pane.relPath}`
        : pane.relPath
      : displayName,
  );
  let hasDiff = $derived(pane.diff !== null && pane.diff.hunkCount > 0);
  let canGoBack = $derived(pane.navIndex > 0);
  let canGoForward = $derived(pane.navIndex < pane.navHistory.length - 1);
  let docCssVars = $derived(
    `--doc-font-size: ${fontSize}px; --doc-font-family: ${docFontStack}; --doc-max-width: ${lineWidth}ch; --doc-line-height: ${docLineHeight}; --doc-paragraph-gap: ${paragraphSpacing}px; --doc-code-wrap: ${codeWordWrap ? "pre-wrap" : "pre"}; --doc-code-overflow: ${codeWordWrap ? "hidden" : "auto"}; --doc-code-break: ${codeWordWrap ? "anywhere" : "normal"};`,
  );
  let diffChipCount = $derived.by(() => {
    if (!pane.diff) return "";
    if (pane.diff.addedLines > 0 && pane.diff.removedLines > 0) {
      return `+${pane.diff.addedLines} -${pane.diff.removedLines}`;
    }
    if (pane.diff.addedLines > 0) return `+${pane.diff.addedLines}`;
    if (pane.diff.removedLines > 0) return `-${pane.diff.removedLines}`;
    return "";
  });
  let openCommentCount = $derived(
    pane.comments.filter((c) => c.status !== "resolved").length,
  );
  let outlineHeadings = $derived(pane.document?.headings ?? []);
  let outlineVisible = $derived(
    Boolean(pane.showOutline) && !isEditing && outlineHeadings.length > 0,
  );
  let outlineAsPopover = $derived(contentRowWidth > 0 && contentRowWidth < 660);
  let realityAsPopover = $derived(contentRowWidth > 0 && contentRowWidth < 740);
  let isNarrowPane = $derived(paneWidth > 0 && paneWidth < 520);
  let isUltraNarrowPane = $derived(paneWidth > 0 && paneWidth < 380);
  let latestProv = $derived(
    pane.provenance && pane.provenance.length > 0 ? pane.provenance[0] : null,
  );
  let realityWarningCount = $derived(
    pane.realityReport
      ? pane.realityReport.missingPaths + pane.realityReport.unknownScripts
      : 0,
  );
  let actionableRealityFindings = $derived(
    (pane.realityReport?.findings ?? []).filter(
      (f) =>
        f.severity === "outOfRoot" ||
        f.severity === "missingPath" ||
        f.severity === "lineOutOfRange" ||
        f.severity === "unknownScript",
    ),
  );
  let informationalRealityFindings = $derived(
    (pane.realityReport?.findings ?? []).filter(
      (f) =>
        f.severity === "ambiguousPath" ||
        f.severity === "unresolvedName" ||
        f.severity === "unknownSymbol",
    ),
  );
  let realityVisible = $derived(
    Boolean(pane.showReality) && pane.indexedFileId !== null,
  );
  let realitySeverityLabel = (sev: string): string => {
    switch (sev) {
      case "outOfRoot":
        return "Outside project";
      case "missingPath":
        return "Missing path";
      case "unresolvedName":
        return "Bare name";
      case "ambiguousPath":
        return "Ambiguous";
      case "lineOutOfRange":
        return "Line out of range";
      case "unknownScript":
        return "Unknown script";
      default:
        return "Not yet in repo";
    }
  };
  function closeToolbarMenu(restoreFocus = false): void {
    toolbarMenuOpen = false;
    if (restoreFocus) {
      toolbarMoreBtnEl?.focus();
    }
  }
  function handleToolbarMenuKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeToolbarMenu(true);
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const menu = toolbarMenuEl;
    if (!menu) return;
    const items = Array.from(
      menu.querySelectorAll<HTMLButtonElement>("button[role='menuitem']:not(:disabled)"),
    );
    if (items.length === 0) return;
    event.preventDefault();
    const cur = items.indexOf(document.activeElement as HTMLButtonElement);
    const nextIdx =
      event.key === "ArrowDown"
        ? (cur + 1 + items.length) % items.length
        : (cur - 1 + items.length) % items.length;
    items[nextIdx]?.focus();
  }
  let wordCount = $derived.by(() => {
    if (isEditing) {
      const txt = pane.editorCurrentText.trim();
      return txt ? txt.split(/\s+/).length : 0;
    }
    if (!pane.document) return 0;
    if (typeof pane.document.wordCount === "number") {
      return pane.document.wordCount;
    }
    if (pane.document.mode === "plainText") {
      const txt = pane.document.plainText.trim();
      return txt ? txt.split(/\s+/).length : 0;
    }
    const stripped = pane.document.html.replace(/<[^>]+>/g, " ").trim();
    return stripped ? stripped.split(/\s+/).length : 0;
  });
  let readingTimeLabel = $derived(
    wordCount === 0
      ? "0 words"
      : `${wordCount.toLocaleString()} ${wordCount === 1 ? "word" : "words"} · ${Math.max(1, Math.ceil(wordCount / 220))} min read`,
  );
  let activeDiffMode = $derived(
    pane.diffViewMode ??
      (preferredDiffMode !== "auto"
        ? preferredDiffMode
        : paneWidth >= SPLIT_DIFF_BREAKPOINT
          ? "split"
          : "lines"),
  );
  let useSplitDiff = $derived(
    activeDiffMode === "split" &&
      paneWidth >= SPLIT_DIFF_BREAKPOINT &&
      (pane.diff?.splitRows?.length ?? 0) > 0,
  );
  function toggleSectionExpanded(id: number): void {
    const next = new Set(expandedSectionIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    expandedSectionIds = next;
  }
  function sectionKindLabel(kind: SectionChangeKind, oldIdx: number | null, newIdx: number | null, similarity: number): string {
    switch (kind) {
      case "moved":
        return `Moved #${oldIdx ?? "?"} → #${newIdx ?? "?"}`;
      case "movedAndEdited":
        return `Moved #${oldIdx ?? "?"} → #${newIdx ?? "?"} · Edited`;
      case "renamed":
        return `Renamed (${Math.round(similarity * 100)}%)`;
      case "rewritten":
        return `Rewritten (${Math.round(similarity * 100)}%)`;
      case "edited":
        return "Edited";
      case "added":
        return "Added";
      case "removed":
        return "Removed";
      default:
        return "Unchanged";
    }
  }
  let plainTextTruncated = $derived(
    pane.document !== null &&
      pane.document.mode === "plainText" &&
      pane.document.plainText.length > MAX_PLAIN_TEXT_PREVIEW &&
      !showFullPlainText,
  );
  let displayedPlainText = $derived(
    pane.document && pane.document.mode === "plainText"
      ? plainTextTruncated
        ? pane.document.plainText.slice(0, MAX_PLAIN_TEXT_PREVIEW)
        : pane.document.plainText
      : "",
  );
  let docIdentity = $derived(
    `${pane.paneId}\0${pane.indexedFileId ?? ""}\0${pane.sessionFileId ?? ""}\0${pane.document?.fileId ?? ""}\0${pane.showDiff ? "diff" : "read"}`,
  );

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
      const end = i;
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
    pane.diff
      ? buildCollapsibleItems<SplitDiffRow>(
          pane.diff.splitRows ?? [],
          pane.expandedDiffRuns,
        )
      : [],
  );
  let displayedUnifiedItems = $derived(
    pane.diff
      ? buildCollapsibleItems(pane.diff.lines, pane.expandedDiffRuns)
      : [],
  );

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

  // Track pane body width (for split vs unified diff) and outer content-row width
  // (for side-panel docking vs popover, avoiding dock/undock ResizeObserver loops).
  $effect(() => {
    const body = bodyEl ?? paneEl;
    const row = contentRowEl ?? paneEl;
    if (!body && !row) return;
    if (body) paneWidth = body.clientWidth;
    if (row) contentRowWidth = row.clientWidth;
    const ro = new ResizeObserver(() => {
      if (body) paneWidth = body.clientWidth;
      if (row) contentRowWidth = row.clientWidth;
    });
    if (body) ro.observe(body);
    if (row && row !== body) ro.observe(row);
    return () => ro.disconnect();
  });

  // Close the responsive toolbar overflow menu when widening or clicking outside.
  $effect(() => {
    if (!isNarrowPane && toolbarMenuOpen) {
      toolbarMenuOpen = false;
    }
  });

  $effect(() => {
    if (!toolbarMenuOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      if (toolbarMenuWrapEl && !toolbarMenuWrapEl.contains(e.target as Node)) {
        toolbarMenuOpen = false;
      }
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    void tick().then(() => {
      const first = toolbarMenuEl?.querySelector<HTMLButtonElement>(
        "button[role='menuitem']:not(:disabled)",
      );
      first?.focus();
    });
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
    };
  });

  // Reset plain-text expansion when switching documents.
  $effect(() => {
    const key = `${pane.paneId}\0${pane.indexedFileId ?? ""}\0${pane.sessionFileId ?? ""}\0${pane.document?.fileId ?? ""}`;
    if (key !== lastPlainDocKey) {
      lastPlainDocKey = key;
      showFullPlainText = false;
    }
  });

  // Restore scrollTop independently on mount, document/view switch, or exit from edit mode.
  $effect(() => {
    const el = bodyEl;
    const id = docIdentity;
    if (!el || isEditing) {
      lastRestoredIdentity = "";
      restoreToken += 1;
      if (restoreRafId !== null) {
        cancelAnimationFrame(restoreRafId);
        restoreRafId = null;
      }
      restoringScroll = false;
      return;
    }
    if (id === lastRestoredIdentity) return;
    lastRestoredIdentity = id;
    const token = ++restoreToken;
    if (restoreRafId !== null) {
      cancelAnimationFrame(restoreRafId);
      restoreRafId = null;
    }
    const targetScroll = untrack(() => pane.scrollTop);
    restoringScroll = true;
    void tick().then(() => {
      if (token !== restoreToken) return;
      if (bodyEl === el && docIdentity === id) {
        el.scrollTop = Math.max(0, targetScroll);
      }
      if (typeof requestAnimationFrame === "function") {
        restoreRafId = requestAnimationFrame(() => {
          restoreRafId = null;
          if (token === restoreToken) {
            restoringScroll = false;
          }
        });
      } else {
        restoringScroll = false;
      }
    });
  });

  // Preserve scroll ratio when reading text size changes.
  $effect.pre(() => {
    const nextSize = fontSize;
    const prevSize = lastTrackedFontSize;
    lastTrackedFontSize = nextSize;
    if (prevSize === null || prevSize === nextSize || isEditing || restoringScroll) {
      return;
    }
    const el = bodyEl;
    if (!el) return;
    const maxPrev = el.scrollHeight - el.clientHeight;
    const ratio = maxPrev > 0 ? el.scrollTop / maxPrev : 0;
    const prevTop = el.scrollTop;
    const token = ++restoreToken;
    if (fontScrollRafId !== null) {
      cancelAnimationFrame(fontScrollRafId);
      fontScrollRafId = null;
    }
    restoringScroll = true;
    void tick().then(() => {
      if (token !== restoreToken) return;
      const run = () => {
        fontScrollRafId = null;
        if (token !== restoreToken) return;
        if (bodyEl === el && !isEditing) {
          const maxNext = Math.max(0, el.scrollHeight - el.clientHeight);
          const nextTop = maxPrev > 0 ? Math.round(ratio * maxNext) : prevTop;
          el.scrollTop = nextTop;
          onScrollTopChange?.(pane.paneId, nextTop);
        }
        restoringScroll = false;
      };
      if (typeof requestAnimationFrame === "function") {
        fontScrollRafId = requestAnimationFrame(run);
      } else {
        run();
      }
    });
  });

  // Cancel any pending scroll-restore frame on unmount.
  $effect(() => {
    return () => {
      restoreToken += 1;
      if (restoreRafId !== null) {
        cancelAnimationFrame(restoreRafId);
        restoreRafId = null;
      }
      if (fontScrollRafId !== null) {
        cancelAnimationFrame(fontScrollRafId);
        fontScrollRafId = null;
      }
      restoringScroll = false;
    };
  });

  // Observe pane visibility inside the outer strip (or viewport when omitted).
  $effect(() => {
    const el = paneEl;
    if (!el) return;
    if (typeof IntersectionObserver === "undefined") {
      isIntersecting = true;
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[entries.length - 1];
        if (!entry) {
          isIntersecting = false;
          return;
        }
        const rootWidth = entry.rootBounds?.width;
        const coversViewportWidth =
          rootWidth !== undefined &&
          rootWidth > 0 &&
          entry.boundingClientRect.width >= rootWidth;
        isIntersecting =
          entry.isIntersecting &&
          (entry.intersectionRatio >= 0.25 || coversViewportWidth);
      },
      {
        root: stripRootEl ?? null,
        threshold: [0, 0.05, 0.25],
      },
    );
    observer.observe(el);
    return () => {
      observer.disconnect();
      isIntersecting = false;
    };
  });

  // Mark indexed file read when genuinely visible, loaded, and not yet marked.
  $effect(() => {
    const fileId = pane.indexedFileId;
    const visibleNow =
      isIntersecting &&
      !isMinimized &&
      !isHiddenByMax &&
      fileId !== null &&
      !pane.visibleMarkedRead &&
      !pane.loading &&
      pane.document !== null &&
      !pane.errorMsg &&
      !pane.fileMissing;

    if (!visibleNow) {
      if (!isIntersecting || isMinimized || isHiddenByMax || fileId === null) {
        lastNotifiedVisibleKey = "";
      }
      return;
    }

    const notifyKey = `${pane.paneId}\0${fileId}`;
    if (notifyKey === lastNotifiedVisibleKey) return;
    lastNotifiedVisibleKey = notifyKey;
    untrack(() => {
      onBecameVisible?.(fileId);
    });
  });

  // Hydrate local images, syntax highlight, and Mermaid after mount / docRenderKey change.
  $effect(() => {
    const el = articleEl;
    const doc = pane.document;
    const _key = docRenderKey;
    const _editing = isEditing;
    const _showDiff = pane.showDiff;
    if (!el || !doc || doc.mode !== "markdown" || _editing || _showDiff) return;
    void doc.html;
    untrack(() => {
      onEnhanceRendered?.(el, pane);
    });
  });

  // Enable GFM task checkboxes for indexed, non-missing, read-mode documents and delegate writes.
  $effect(() => {
    const el = articleEl;
    const doc = pane.document;
    const interactive =
      interactiveCheckboxes &&
      !isEditing &&
      !pane.showDiff &&
      pane.indexedFileId !== null &&
      !pane.fileMissing &&
      doc?.mode === "markdown";
    const _html = doc?.html;
    const _key = docRenderKey;
    if (!el || !_html) return;
    const inputs = el.querySelectorAll<HTMLInputElement>(
      'input[type="checkbox"][data-task-index]',
    );
    const cleanups: Array<() => void> = [];
    for (const input of inputs) {
      input.disabled = !interactive;
      if (!interactive) continue;
      const idx = Number.parseInt(input.dataset.taskIndex ?? "", 10);
      if (!Number.isFinite(idx) || idx < 0) continue;
      const handler = () => {
        onToggleCheckbox?.(pane.paneId, idx);
      };
      input.addEventListener("change", handler);
      cleanups.push(() => input.removeEventListener("change", handler));
    }
    return () => {
      for (const off of cleanups) off();
    };
  });

  function updateActiveHeading(): void {
    if (!bodyEl || !articleEl || outlineHeadings.length === 0) return;
    const nodes = articleEl.querySelectorAll<HTMLElement>(
      "h1, h2, h3, h4, h5, h6",
    );
    if (nodes.length === 0) return;
    const threshold = bodyEl.scrollTop + 64;
    let current = 0;
    for (let i = 0; i < nodes.length; i++) {
      if (nodes[i].offsetTop <= threshold) {
        current = i;
      } else {
        break;
      }
    }
    activeHeadingIdx = current;
  }

  function jumpToHeading(index: number): void {
    if (!bodyEl || !articleEl) return;
    const heading = outlineHeadings[index];
    let target: HTMLElement | null = null;
    if (heading?.slug) {
      const marker = articleEl.querySelector<HTMLElement>(
        `[data-anchor="${CSS.escape(heading.slug)}"]`,
      );
      target = marker?.closest<HTMLElement>("h1, h2, h3, h4, h5, h6") ?? marker;
    }
    if (!target) {
      const nodes = articleEl.querySelectorAll<HTMLElement>(
        "h1, h2, h3, h4, h5, h6",
      );
      target = nodes[index] ?? null;
    }
    if (!target) return;
    activeHeadingIdx = index;
    bodyEl.scrollTo({
      top: Math.max(0, target.offsetTop - 16),
      behavior: window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
        ? "auto"
        : "smooth",
    });
  }

  export function scrollToAnchor(slug: string): void {
    if (!bodyEl || !articleEl || !slug) return;
    const marker = articleEl.querySelector<HTMLElement>(
      `[data-anchor="${CSS.escape(slug)}"]`,
    );
    const target =
      marker?.closest<HTMLElement>("h1, h2, h3, h4, h5, h6") ?? marker;
    if (!target) return;
    bodyEl.scrollTo({
      top: Math.max(0, target.offsetTop - 16),
      behavior: window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
        ? "auto"
        : "smooth",
    });
  }

  function handleArticleClick(event: MouseEvent): void {
    const el = event.target as HTMLElement | null;
    const internal = el?.closest<HTMLElement>("[data-internal-kind]");
    if (internal) {
      event.preventDefault();
      event.stopPropagation();
      const kind = internal.dataset.internalKind;
      const rawTarget = internal.dataset.internalTarget ?? "";
      if (kind === "anchor") {
        scrollToAnchor(rawTarget);
      } else if (kind === "file") {
        const [filePart, anchorPart] = rawTarget.split("#");
        onInternalLinkClick?.(
          pane.paneId,
          filePart ?? rawTarget,
          anchorPart ?? null,
          event.metaKey || event.ctrlKey,
        );
      }
      return;
    }
    onDocumentClick?.(event);
  }

  function handleArticleDblClick(event: MouseEvent): void {
    if (!event.altKey || !onJumpToSourceLine || pane.indexedFileId === null) return;
    const el = event.target as HTMLElement | null;
    const block = el?.closest<HTMLElement>("[data-line-start]");
    const raw = block?.dataset.lineStart;
    if (!raw) return;
    const line = Number.parseInt(raw, 10);
    if (!Number.isFinite(line) || line < 1) return;
    event.preventDefault();
    event.stopPropagation();
    onJumpToSourceLine(pane.paneId, line);
  }

  function handleBodyScroll(event: Event): void {
    if (isEditing || restoringScroll) return;
    const el = event.currentTarget as HTMLDivElement;
    onScrollTopChange?.(pane.paneId, el.scrollTop);
    if (outlineVisible) updateActiveHeading();
  }

  function handleToolbarContextMenu(event: MouseEvent): void {
    if (!onToolbarContextMenu) return;
    event.preventDefault();
    event.stopPropagation();
    onToolbarContextMenu(pane.paneId, event);
  }

  function handleBodyContextMenu(event: MouseEvent): void {
    onBodyContextMenu?.(pane.paneId, event);
  }
  function handlePaneKeydown(event: KeyboardEvent): void {
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable)
    ) {
      return;
    }
    if (
      event.key === "R" &&
      event.shiftKey &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey &&
      pane.showDiff &&
      activeDiffMode !== "sections" &&
      pane.indexedFileId !== null &&
      pane.diff &&
      pane.diff.hunkCount > 0 &&
      onRevertHunk
    ) {
      event.preventDefault();
      pendingRevertHunkIdx = pane.activeHunk;
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class={["document-pane", { focused: isFocused, translucent, maximized: isMaximized }]}
  aria-label={displayName}
  data-pane-id={pane.paneId}
  bind:this={paneEl}
  onpointerdown={() => onFocus?.(pane.paneId)}
  onkeydown={handlePaneKeydown}
>
  <header
    class={["pane-toolbar", { focused: isFocused }]}
    oncontextmenu={handleToolbarContextMenu}
  >
    <div class="pane-toolbar-left">
      <button
        type="button"
        class="icon-btn drag-grip"
        aria-label="Reorder pane"
        data-tooltip
        onpointerdown={onDragPointerDown}
        onpointermove={onDragPointerMove}
        onpointerup={onDragPointerUp}
        onpointercancel={onDragPointerCancel}
        onkeydown={onDragKeyDown}
      >
        <GripVertical size={16} strokeWidth={1.75} />
      </button>

      {#if !isUltraNarrowPane}
        <button
          type="button"
          class="icon-btn"
          disabled={!canGoBack}
          aria-label="Back"
          data-tooltip
          onclick={() => onBack?.(pane.paneId)}
        >
          <ChevronLeft size={16} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="icon-btn"
          disabled={!canGoForward}
          aria-label="Forward"
          data-tooltip
          onclick={() => onForward?.(pane.paneId)}
        >
          <ChevronRight size={16} strokeWidth={1.75} />
        </button>
      {/if}

      <div class="pane-title-group" title={pathTooltip}>
        <span class="pane-filename">{displayName}</span>
        {#if pane.editorDirty}
          <span
            class="dirty-dot"
            role="status"
            aria-label="Unsaved changes"
          ></span>
        {/if}
        {#if pane.fileMissing}
          <span class="missing-tag">missing</span>
        {/if}
      </div>
    </div>

    <div class="pane-toolbar-right">
      {#if hasDiff}
        <button
          type="button"
          class={["diff-chip-btn", { active: pane.showDiff }]}
          aria-label="Show changes"
          aria-pressed={pane.showDiff}
          data-tooltip
          onclick={() => onToggleDiff?.(pane.paneId)}
        >
          <FileDiff size={14} strokeWidth={1.75} />
          {#if diffChipCount}
            <span class="diff-chip-count">{diffChipCount}</span>
          {/if}
        </button>
      {/if}

      {#if pane.indexedFileId !== null}
        <button
          type="button"
          class={[
            "reality-pill-btn",
            {
              active: Boolean(pane.showReality),
              "has-issues": realityWarningCount > 0,
            },
          ]}
          aria-label="Reality Check"
          aria-pressed={Boolean(pane.showReality)}
          title="Reality Check (⇧⌘C)"
          data-tooltip
          onclick={() => onToggleReality?.(pane.paneId)}
        >
          {#if realityWarningCount > 0}
            <TriangleAlert size={13} strokeWidth={1.9} />
            <span class="diff-chip-count">{realityWarningCount}</span>
          {:else}
            <ShieldCheck size={14} strokeWidth={1.75} />
          {/if}
        </button>
      {/if}

      {#if !isNarrowPane}
        <button
          type="button"
          class={["icon-btn", { active: Boolean(pane.showOutline) }]}
          disabled={outlineHeadings.length === 0 || isEditing}
          aria-label="Outline"
          aria-pressed={Boolean(pane.showOutline)}
          title="Outline (⌘⇧L)"
          data-tooltip
          onclick={() => onToggleOutline?.(pane.paneId)}
        >
          <ListTree size={16} strokeWidth={1.75} />
        </button>
      {/if}

      <button
        type="button"
        class={["icon-btn", { active: pane.editMode }]}
        disabled={pane.indexedFileId === null}
        aria-label="Edit"
        aria-pressed={pane.editMode}
        data-tooltip
        onclick={() => onToggleEdit?.(pane.paneId)}
      >
        <Pencil size={16} strokeWidth={1.75} />
      </button>

      {#if !isNarrowPane}
        <button
          type="button"
          class="icon-btn"
          disabled={pane.indexedFileId === null}
          aria-label="History"
          data-tooltip
          onclick={() => onOpenHistory?.(pane.paneId)}
        >
          <History size={16} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="icon-btn"
          disabled={!pane.document}
          aria-label="Share"
          title="Share, export, or print"
          data-tooltip
          onclick={(e) => onShare?.(pane.paneId, e)}
        >
          <Share size={16} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="icon-btn"
          aria-label="Open in editor"
          data-tooltip
          onclick={() => onOpenExternal?.(pane.paneId)}
        >
          <SquarePen size={16} strokeWidth={1.75} />
        </button>
      {/if}

      <button
        type="button"
        class={["icon-btn", { active: isMaximized }]}
        aria-label={isMaximized ? "Restore pane" : "Maximize pane"}
        aria-pressed={isMaximized}
        data-tooltip
        onclick={() => onToggleMaximize?.(pane.paneId)}
      >
        {#if isMaximized}
          <Minimize2 size={16} strokeWidth={1.75} />
        {:else}
          <Maximize2 size={16} strokeWidth={1.75} />
        {/if}
      </button>

      {#if !isUltraNarrowPane}
        <button
          type="button"
          class="icon-btn"
          aria-label="Minimize pane"
          data-tooltip
          onclick={() => onMinimize?.(pane.paneId)}
        >
          <Minus size={16} strokeWidth={1.75} />
        </button>
      {/if}

      {#if isNarrowPane}
        <div class="toolbar-overflow-wrap" bind:this={toolbarMenuWrapEl}>
          <button
            bind:this={toolbarMoreBtnEl}
            type="button"
            class={["icon-btn", { active: toolbarMenuOpen }]}
            aria-label="More pane actions"
            aria-haspopup="menu"
            aria-expanded={toolbarMenuOpen}
            title="More actions"
            data-tooltip
            onclick={() => (toolbarMenuOpen = !toolbarMenuOpen)}
          >
            <MoreHorizontal size={16} strokeWidth={1.75} />
          </button>

          {#if toolbarMenuOpen}
            <div
              bind:this={toolbarMenuEl}
              class="toolbar-overflow-menu"
              role="menu"
              tabindex="-1"
              aria-label="Pane actions"
              onkeydown={handleToolbarMenuKeydown}
            >
              {#if isUltraNarrowPane}
                <button
                  type="button"
                  role="menuitem"
                  class="toolbar-menu-item"
                  disabled={!canGoBack}
                  onclick={() => {
                    closeToolbarMenu();
                    onBack?.(pane.paneId);
                  }}
                >
                  <ChevronLeft size={14} strokeWidth={1.75} />
                  <span>Back</span>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  class="toolbar-menu-item"
                  disabled={!canGoForward}
                  onclick={() => {
                    closeToolbarMenu();
                    onForward?.(pane.paneId);
                  }}
                >
                  <ChevronRight size={14} strokeWidth={1.75} />
                  <span>Forward</span>
                </button>
                <div class="toolbar-menu-sep" role="separator"></div>
              {/if}

              <button
                type="button"
                role="menuitem"
                class="toolbar-menu-item"
                disabled={outlineHeadings.length === 0 || isEditing}
                onclick={() => {
                  closeToolbarMenu();
                  onToggleOutline?.(pane.paneId);
                }}
              >
                <ListTree size={14} strokeWidth={1.75} />
                <span>{pane.showOutline ? "Hide outline" : "Outline"}</span>
              </button>

              <button
                type="button"
                role="menuitem"
                class="toolbar-menu-item"
                disabled={pane.indexedFileId === null}
                onclick={() => {
                  closeToolbarMenu();
                  onOpenHistory?.(pane.paneId);
                }}
              >
                <History size={14} strokeWidth={1.75} />
                <span>History</span>
              </button>

              <button
                type="button"
                role="menuitem"
                class="toolbar-menu-item"
                disabled={!pane.document}
                onclick={(e) => {
                  closeToolbarMenu();
                  onShare?.(pane.paneId, e);
                }}
              >
                <Share size={14} strokeWidth={1.75} />
                <span>Share or export PDF…</span>
              </button>

              <button
                type="button"
                role="menuitem"
                class="toolbar-menu-item"
                onclick={() => {
                  closeToolbarMenu();
                  onOpenExternal?.(pane.paneId);
                }}
              >
                <SquarePen size={14} strokeWidth={1.75} />
                <span>Open in editor</span>
              </button>

              {#if isUltraNarrowPane}
                <div class="toolbar-menu-sep" role="separator"></div>
                <button
                  type="button"
                  role="menuitem"
                  class="toolbar-menu-item"
                  onclick={() => {
                    closeToolbarMenu();
                    onMinimize?.(pane.paneId);
                  }}
                >
                  <Minus size={14} strokeWidth={1.75} />
                  <span>Minimize pane</span>
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      <button
        type="button"
        class="icon-btn"
        aria-label="Close pane"
        data-tooltip
        onclick={() => onClose?.(pane.paneId)}
      >
        <X size={16} strokeWidth={1.75} />
      </button>
    </div>
  </header>

  {#if pane.activeReview && onSubmitReview}
    {#key pane.activeReview.requestId}
      <ReviewActionBar
        agent={pane.activeReview.agent}
        promptSummary={pane.activeReview.promptSummary}
        {openCommentCount}
        submitting={Boolean(pane.reviewSubmitting)}
        onApprove={(note) => onSubmitReview(pane.paneId, "approved", note)}
        onSendBack={(note) => onSubmitReview(pane.paneId, "changes_requested", note)}
        onDismiss={() => onSubmitReview(pane.paneId, "dismissed", null)}
      />
    {/key}
  {/if}

  {#if showProvenanceBar && latestProv}
    <div class="prov-bar">
      <button
        type="button"
        class="prov-summary-btn"
        aria-expanded={provExpanded}
        onclick={() => (provExpanded = !provExpanded)}
      >
        <span class="prov-items">
          {#if provExpanded}
            <ChevronDown size={12} strokeWidth={2} />
          {:else}
            <ChevronRight size={12} strokeWidth={2} />
          {/if}
          {#if latestProv.agent}
            <span class="prov-agent">{latestProv.agent}</span>
          {/if}
          {#if latestProv.gitBranch}
            <span class="prov-meta">{latestProv.gitBranch}</span>
          {/if}
          {#if latestProv.sessionId}
            <span class="prov-meta prov-mono">{latestProv.sessionId.slice(0, 8)}</span>
          {/if}
          {#if !provExpanded && latestProv.promptSummary}
            <span class="prov-prompt">“{latestProv.promptSummary}”</span>
          {/if}
        </span>
        <span class="prov-source">{latestProv.source}</span>
      </button>
      {#if provExpanded}
        <div class="prov-detail">
          {#if latestProv.promptSummary}
            <p class="prov-full-prompt">{latestProv.promptSummary}</p>
          {/if}
          <div class="prov-meta-row">
            {#if latestProv.repoName}<span>Repo: {latestProv.repoName}</span>{/if}
            {#if latestProv.sessionId}<span>Session: <code class="prov-mono">{latestProv.sessionId}</code></span>{/if}
            <span>Source: {latestProv.source}</span>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <div class="pane-content-row" bind:this={contentRowEl}>
  <div
    class={["pane-body", { "is-editing": isEditing }]}
    bind:this={bodyEl}
    onscroll={handleBodyScroll}
    oncontextmenu={handleBodyContextMenu}
  >
    {#if pane.errorMsg}
      <div class={["banner", { "editing-banner": isEditing }]} role="alert">
        <span>{pane.errorMsg}</span>
        {#if onDismissError}
          <button
            type="button"
            class="btn"
            onclick={() => onDismissError(pane.paneId)}
          >
            Dismiss
          </button>
        {/if}
      </div>
    {/if}

    {#if pane.fileMissing}
      <div class={["banner", { "editing-banner": isEditing }]} role="status">
        <span>File moved or deleted. Open it again or close this pane.</span>
        <div class="banner-actions">
          {#if onOpenFile}
            <button
              type="button"
              class="btn"
              onclick={() => onOpenFile(pane.paneId)}
            >
              Open file
            </button>
          {/if}
          {#if onClose}
            <button
              type="button"
              class="btn"
              onclick={() => onClose(pane.paneId)}
            >
              Close pane
            </button>
          {/if}
        </div>
      </div>
    {/if}

    {#if isEditing && pane.editorSource !== null && pane.indexedFileId !== null}
      {#if pane.editorNotice}
        <div class="banner editing-banner" role="status">
          <span>{pane.editorNotice}</span>
          {#if onDismissEditorNotice}
            <button
              type="button"
              class="btn"
              onclick={() => onDismissEditorNotice(pane.paneId)}
            >
              Dismiss
            </button>
          {/if}
        </div>
      {/if}

      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="editor-host-wrap"
        style={docCssVars}
        onclick={onEditorPreviewClick}
      >
        {#key pane.indexedFileId}
          <EditorPane
            fileName={displayName}
            source={pane.editorSource}
            saving={pane.editorSaving}
            {historyBackupAvailable}
            {translucent}
            {fontSize}
            {vimMode}
            tabSize={editorTabSize}
            wordWrap={editorWordWrap}
            conflict={pane.editorConflict}
            saveError={pane.editorSaveError}
            previewDoc={pane.editorPreviewDoc}
            showPreview={pane.editorShowPreview}
            initialJumpLine={pane.pendingJumpLine ?? null}
            onJumpLineConsumed={() => onJumpLineConsumed?.(pane.paneId)}
            onDirtyChange={(dirty) => onEditorDirtyChange?.(pane.paneId, dirty)}
            onContentChange={(content) =>
              onEditorContentChange?.(pane.paneId, content)}
            onSave={(content, expectedHash) =>
              onEditorSave?.(pane.paneId, content, expectedHash)}
            onTakeTheirs={() => onEditorTakeTheirs?.(pane.paneId)}
            onCompareConflict={() => onEditorCompareConflict?.(pane.paneId)}
            onTogglePreview={() => onEditorTogglePreview?.(pane.paneId)}
            onClose={() => onEditorClose?.(pane.paneId)}
          />
        {/key}
      </div>
    {:else if !pane.document}
      <div class="pane-empty">
        <p class="muted-text">
          {#if pane.loading}
            Loading…
          {:else if pane.errorMsg}
            Could not open this document.
          {:else}
            Select a file to read.
          {/if}
        </p>
      </div>
    {:else if pane.showDiff && pane.diff}
      <section class="diff-view" aria-label="Changes since last reviewed">
        <div class="diff-bar">
          <span class="diff-stats">
            <span class="diff-stat-add">+{pane.diff.addedLines}</span>
            <span class="diff-stat-del">-{pane.diff.removedLines}</span>
          </span>

          <div class="diff-nav">
            <div class="diff-mode-group" role="tablist" aria-label="Diff view mode">
              <button
                type="button"
                role="tab"
                aria-selected={activeDiffMode === "lines"}
                class={["diff-mode-btn", { active: activeDiffMode === "lines" }]}
                onclick={() => onSetDiffViewMode?.(pane.paneId, "lines")}
              >
                Lines
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeDiffMode === "split"}
                class={["diff-mode-btn", { active: activeDiffMode === "split" }]}
                onclick={() => onSetDiffViewMode?.(pane.paneId, "split")}
              >
                Split
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeDiffMode === "sections"}
                class={["diff-mode-btn", { active: activeDiffMode === "sections" }]}
                onclick={() => {
                  pendingRevertHunkIdx = null;
                  onSetDiffViewMode?.(pane.paneId, "sections");
                }}
              >
                Sections
              </button>
            </div>

            {#if activeDiffMode !== "sections"}
              <span class="diff-hunk-label">
                {pane.activeHunk + 1} / {pane.diff.hunkCount}
              </span>
              <button
                type="button"
                class="icon-btn"
                aria-label="Previous change"
                data-tooltip
                onclick={() => onJumpHunk?.(pane.paneId, -1)}
              >
                <ChevronUp size={16} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                class="icon-btn"
                aria-label="Next change"
                data-tooltip
                onclick={() => onJumpHunk?.(pane.paneId, 1)}
              >
                <ChevronDown size={16} strokeWidth={1.75} />
              </button>
              {#if pane.indexedFileId !== null && pane.diff.hunkCount > 0 && onRevertHunk}
                <button
                  type="button"
                  class="btn"
                  disabled={Boolean(pane.revertingHunk)}
                  title="Revert active change hunk (⇧R)"
                  onclick={() => {
                    pendingRevertHunkIdx = pane.activeHunk;
                  }}
                >
                  Revert hunk
                </button>
              {/if}
            {/if}
            {#if pane.indexedFileId !== null}
              <button
                type="button"
                class="btn"
                onclick={() => onMarkReviewed?.(pane.paneId)}
              >
                Mark reviewed
              </button>
            {/if}
            <button
              type="button"
              class="btn"
              onclick={() => onToggleDiff?.(pane.paneId)}
            >
              Read view
            </button>
          </div>
        </div>

        {#if pendingRevertHunkIdx !== null && onRevertHunk}
          <div class="banner" role="alertdialog" aria-label="Confirm revert hunk">
            <span>
              Revert change {pendingRevertHunkIdx + 1} of {pane.diff.hunkCount} back to last reviewed?
              {#if !historyBackupAvailable}
                History is off — there is no backup copy of the current file.
              {/if}
            </span>
            <div class="banner-actions">
              <button
                type="button"
                class="btn"
                onclick={() => (pendingRevertHunkIdx = null)}
              >
                Cancel
              </button>
              <button
                type="button"
                class="btn"
                disabled={Boolean(pane.revertingHunk)}
                onclick={() => {
                  const idx = pendingRevertHunkIdx!;
                  pendingRevertHunkIdx = null;
                  onRevertHunk(pane.paneId, idx, !historyBackupAvailable);
                }}
              >
                Confirm revert
              </button>
            </div>
          </div>
        {/if}

        {#if pane.diff.notice}
          <div class="banner" role="status">
            <span>{pane.diff.notice}</span>
          </div>
        {/if}

        {#if activeDiffMode === "sections"}
          <div class="section-diff-list" role="region" aria-label="Section-level changes">
            {#if pane.sectionDiffLoading}
              <p class="muted-text">Analyzing document sections…</p>
            {:else if !pane.sectionDiff}
              <p class="muted-text">No section comparison available.</p>
            {:else if pane.sectionDiff.fellBackToLineDiff}
              <div class="banner" role="status">
                <span>Too many sections to summarize ({pane.sectionDiff.fallbackReason}). Showing line diff instead.</span>
                <button
                  type="button"
                  class="btn"
                  onclick={() => onSetDiffViewMode?.(pane.paneId, "lines")}
                >
                  Lines view
                </button>
              </div>
            {:else}
              <div class="section-diff-summary">
                {#if pane.sectionDiff.movedCount > 0}<span>{pane.sectionDiff.movedCount} moved</span>{/if}
                {#if pane.sectionDiff.editedCount > 0}<span>{pane.sectionDiff.editedCount} edited</span>{/if}
                {#if pane.sectionDiff.addedCount > 0}<span>{pane.sectionDiff.addedCount} added</span>{/if}
                {#if pane.sectionDiff.removedCount > 0}<span>{pane.sectionDiff.removedCount} removed</span>{/if}
                <span>{pane.sectionDiff.unchangedCount} unchanged</span>
              </div>
              {#each pane.sectionDiff.sections as sec (sec.id)}
                <div class={["section-card", `sec-${sec.kind}`]}>
                  <button
                    type="button"
                    class="section-card-head"
                    aria-expanded={expandedSectionIds.has(sec.id)}
                    onclick={() => toggleSectionExpanded(sec.id)}
                  >
                    <span class="section-card-title">
                      {#if expandedSectionIds.has(sec.id)}
                        <ChevronDown size={14} strokeWidth={1.75} />
                      {:else}
                        <ChevronRight size={14} strokeWidth={1.75} />
                      {/if}
                      <span class="section-heading-text">{sec.heading}</span>
                      {#if sec.oldHeading && sec.oldHeading !== sec.heading}
                        <span class="section-old-heading">← {sec.oldHeading}</span>
                      {/if}
                    </span>
                    <span class="section-card-meta">
                      {#if sec.addedLines > 0}<span class="diff-stat-add">+{sec.addedLines}</span>{/if}
                      {#if sec.removedLines > 0}<span class="diff-stat-del">-{sec.removedLines}</span>{/if}
                      <span class="section-badge">
                        {sectionKindLabel(sec.kind, sec.oldIndex, sec.newIndex, sec.similarity)}
                      </span>
                    </span>
                  </button>
                  {#if expandedSectionIds.has(sec.id)}
                    <div class="section-card-body">
                      {#if sec.lineDiff && sec.lineDiff.lines.length > 0}
                        {#each sec.lineDiff.lines as line, li (li)}
                          <div
                            class={[
                              "diff-line",
                              {
                                "diff-add": line.kind === "insert",
                                "diff-del": line.kind === "delete",
                              },
                            ]}
                          >
                            <span class="diff-lineno">{line.kind === "delete" ? (line.oldLine ?? "") : (line.newLine ?? "")}</span>
                            <span class="diff-sign" aria-hidden="true">{line.kind === "insert" ? "+" : line.kind === "delete" ? "-" : " "}</span>
                            <span class="diff-text">{line.text}</span>
                          </div>
                        {/each}
                      {:else}
                        <p class="section-unchanged-copy">
                          {sec.kind === "moved" ? "Moved intact with identical content." : "No line-level changes in this section."}
                        </p>
                      {/if}
                    </div>
                  {/if}
                </div>
              {/each}
            {/if}
          </div>
        {:else if useSplitDiff}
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
                  onclick={() => onExpandDiffRun?.(pane.paneId, item.runId)}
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
                        item.row.hunkIndex === pane.activeHunk,
                    },
                  ]}
                  data-hunk-start={isFirstRowOfSplitHunk(
                    pane.diff.splitRows,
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
                      <span class="diff-lineno">
                        {item.row.left.lineNo ?? ""}
                      </span>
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
                      <span class="diff-lineno">
                        {item.row.right.lineNo ?? ""}
                      </span>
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
                  onclick={() => onExpandDiffRun?.(pane.paneId, item.runId)}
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
                        item.row.hunkIndex === pane.activeHunk,
                      "diff-selected":
                        pane.selectedDiffRange !== null &&
                        item.idx >= pane.selectedDiffRange.startIdx &&
                        item.idx <= pane.selectedDiffRange.endIdx,
                    },
                  ]}
                  data-hunk-start={isFirstLineOfHunk(pane.diff, item.idx)
                    ? item.row.hunkIndex
                    : undefined}
                  onclick={(e) => onDiffLineClick?.(pane.paneId, item.idx, e)}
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
                        {#if span.changed}<span
                            class={item.row.kind === "delete"
                              ? "diff-word-del"
                              : "diff-word-add"}
                          >{span.text}</span>{:else}{span.text}{/if}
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
    {:else if pane.document.mode === "plainText"}
      <section
        class="doc-wrap"
        style={docCssVars}
        aria-label="Plain text document"
      >
        {#if plainTextTruncated}
          <div class="banner" role="status">
            <span>
              Showing first 256 KB of {(
                pane.document.byteLen /
                (1024 * 1024)
              ).toFixed(1)} MB plain-text file.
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
        style={docCssVars}
        bind:this={articleEl}
        onclick={handleArticleClick}
        ondblclick={handleArticleDblClick}
      >
        {#if pane.document.frontMatter}
          <details class="front-matter-box" open={expandFrontMatter}>
            <summary class="front-matter-summary">Properties</summary>
            <pre class="front-matter-pre">{pane.document.frontMatter}</pre>
          </details>
        {/if}
        {#key docRenderKey}
          <!-- Sanitized in Rust via comrak (unsafe = false) + ammonia strict allowlist -->
          {@html pane.document.html}
        {/key}
      </article>
    {/if}

    {#if !isEditing && pane.document && pane.indexedFileId !== null && (pane.showComments || pane.commentDraft !== null)}
      <section
        class="comments-panel"
        style={`--doc-max-width: ${lineWidth}ch;`}
        aria-label="Review comments"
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
                onclick={() => onCopyComments?.(pane.paneId)}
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
              aria-label="Close comments"
              data-tooltip
              onclick={() => onCloseComments?.(pane.paneId)}
            >
              <X size={16} strokeWidth={1.75} />
            </button>
          </div>
        </div>

        {#if pane.commentDraft}
          <div class="comment-composer">
            <blockquote class="comment-quote">
              {pane.commentDraft.quote}
            </blockquote>
            <textarea
              class="comment-input"
              rows="3"
              placeholder="Write feedback for the agent (Cmd+Enter to save)…"
              value={pane.commentDraft.body}
              oninput={(e) =>
                onCommentDraftChange?.(
                  pane.paneId,
                  (e.currentTarget as HTMLTextAreaElement).value,
                )}
              onkeydown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                  e.preventDefault();
                  onSubmitComment?.(pane.paneId);
                }
              }}
            ></textarea>
            <div class="composer-actions">
              <button
                type="button"
                class="btn"
                onclick={() => onCancelCommentDraft?.(pane.paneId)}
              >
                Cancel
              </button>
              <button
                type="button"
                class="btn"
                disabled={!pane.commentDraft.body.trim()}
                onclick={() => onSubmitComment?.(pane.paneId)}
              >
                Save comment
              </button>
            </div>
          </div>
        {/if}

        {#if pane.comments.length === 0 && !pane.commentDraft}
          <p class="muted-text">
            Select text or diff lines and press c to add a comment.
          </p>
        {:else if pane.comments.length > 0}
          <div class="comments-list">
            {#each pane.comments as comment (comment.id)}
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
                      aria-label={comment.status === "resolved"
                        ? "Reopen comment"
                        : "Resolve comment"}
                      data-tooltip
                      onclick={() =>
                        onToggleCommentResolved?.(pane.paneId, comment)}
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
                      aria-label="Delete comment"
                      data-tooltip
                      onclick={() => onDeleteComment?.(pane.paneId, comment.id)}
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

  {#if outlineVisible}
    <aside
      class={["outline-panel", { popover: outlineAsPopover }]}
      aria-label="Document outline"
    >
      <div class="outline-header">
        <span class="outline-title">Outline</span>
        <button
          type="button"
          class="icon-btn outline-close-btn"
          aria-label="Close outline"
          data-tooltip
          onclick={() => onToggleOutline?.(pane.paneId)}
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </div>
      <nav class="outline-list">
        {#each outlineHeadings as h, idx (idx)}
          <button
            type="button"
            class={["outline-item", { active: idx === activeHeadingIdx }]}
            style:padding-left={`${8 + Math.max(0, h.level - 1) * 12}px`}
            onclick={(e) => {
              if (e.altKey && h.line && onJumpToSourceLine && pane.indexedFileId !== null) {
                onJumpToSourceLine(pane.paneId, h.line);
              } else {
                jumpToHeading(idx);
              }
            }}
          >
            {h.text}
          </button>
        {/each}
      </nav>
    </aside>
  {/if}

  {#if realityVisible}
    <aside
      class={["outline-panel", "reality-panel", { popover: realityAsPopover }]}
      aria-label="Reality Check"
    >
      <div class="outline-header">
        <span class="outline-title">Reality Check</span>
        <div class="reality-header-actions">
          <button
            type="button"
            class="icon-btn outline-close-btn"
            aria-label="Re-check document"
            title="Re-check paths, scripts, and symbols"
            disabled={Boolean(pane.realityLoading)}
            onclick={() => onRefreshReality?.(pane.paneId)}
          >
            <RefreshCw size={14} strokeWidth={1.75} />
          </button>
          <button
            type="button"
            class="icon-btn outline-close-btn"
            aria-label="Close Reality Check"
            onclick={() => onToggleReality?.(pane.paneId)}
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>
      </div>

      <div class="reality-body">
        {#if pane.realityLoading}
          <p class="reality-empty">Checking paths, scripts, and symbols offline…</p>
        {:else if !pane.realityReport}
          <p class="reality-empty">Click re-check to verify this document against the repo.</p>
        {:else if pane.realityReport.findings.length === 0}
          <p class="reality-clean">All referenced paths, scripts, and symbols look good.</p>
          {#if pane.realityReport.symbolsSkipped}
            <p class="reality-note">Symbol check skipped: {pane.realityReport.symbolsSkipped}</p>
          {/if}
        {:else}
          <div class="reality-counts">
            {#if pane.realityReport.missingPaths > 0}
              <span>{pane.realityReport.missingPaths} missing</span>
            {/if}
            {#if pane.realityReport.unknownScripts > 0}
              <span>{pane.realityReport.unknownScripts} script</span>
            {/if}
            {#if pane.realityReport.lineErrors > 0}
              <span>{pane.realityReport.lineErrors} line</span>
            {/if}
            {#if (pane.realityReport.unresolvedNames ?? 0) > 0}
              <span>{pane.realityReport.unresolvedNames} bare</span>
            {/if}
            {#if (pane.realityReport.ambiguousPaths ?? 0) > 0}
              <span>{pane.realityReport.ambiguousPaths} ambiguous</span>
            {/if}
            {#if pane.realityReport.unknownSymbols > 0}
              <span>{pane.realityReport.unknownSymbols} symbol</span>
            {/if}
          </div>
          {#if pane.realityReport.symbolsSkipped}
            <p class="reality-note">Symbol check skipped: {pane.realityReport.symbolsSkipped}</p>
          {/if}
          {#if actionableRealityFindings.length === 0}
            <p class="reality-clean">No broken paths or unknown scripts.</p>
          {:else}
            <ul class="reality-list">
              {#each actionableRealityFindings as f, idx (`${f.severity}-${f.line}-${f.token}-${idx}`)}
                <li class={["reality-item", `sev-${f.severity}`]}>
                  <div class="reality-item-top">
                    <span class="reality-sev">{realitySeverityLabel(f.severity)}</span>
                    {#if f.line > 0 && onJumpToSourceLine}
                      <button
                        type="button"
                        class="reality-jump-btn"
                        onclick={() => onJumpToSourceLine(pane.paneId, f.line)}
                      >
                        Line {f.line}
                      </button>
                    {/if}
                  </div>
                  <code class="reality-token">{f.token}</code>
                  <p class="reality-msg">{f.message}</p>
                  {#if f.suggestion}
                    <p class="reality-sugg">Did you mean <code>{f.suggestion}</code>?</p>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#if informationalRealityFindings.length > 0}
            <details
              class="reality-info-details"
              open={actionableRealityFindings.length === 0}
            >
              <summary class="reality-info-summary">
                {informationalRealityFindings.length} informational
                {informationalRealityFindings.length === 1 ? "note" : "notes"}
              </summary>
              <ul class="reality-list">
                {#each informationalRealityFindings as f, idx (`${f.severity}-${f.line}-${f.token}-${idx}`)}
                  <li class={["reality-item", `sev-${f.severity}`]}>
                    <div class="reality-item-top">
                      <span class="reality-sev">{realitySeverityLabel(f.severity)}</span>
                      {#if f.line > 0 && onJumpToSourceLine}
                        <button
                          type="button"
                          class="reality-jump-btn"
                          onclick={() => onJumpToSourceLine(pane.paneId, f.line)}
                        >
                          Line {f.line}
                        </button>
                      {/if}
                    </div>
                    <code class="reality-token">{f.token}</code>
                    <p class="reality-msg">{f.message}</p>
                    {#if f.suggestion}
                      <p class="reality-sugg">Did you mean <code>{f.suggestion}</code>?</p>
                    {/if}
                  </li>
                {/each}
              </ul>
            </details>
          {/if}
        {/if}
      </div>
    </aside>
  {/if}
  </div>

  {#if pane.document && showStatsFooter}
    <footer class="pane-footer" aria-label="Document stats">
      <span class="pane-stats">{readingTimeLabel}</span>
    </footer>
  {/if}
</section>

<style>
  .document-pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
    color: var(--text);
    contain: layout paint style;
  }

  .document-pane.translucent {
    background: transparent;
  }

  .document-pane.translucent .pane-toolbar {
    background: color-mix(in srgb, var(--list) 32%, transparent);
  }

  .document-pane.translucent .pane-toolbar.focused,
  .document-pane.translucent .pane-body,
  .document-pane.translucent .diff-view,
  .document-pane.translucent .diff-split,
  .document-pane.translucent .diff-lines {
    background: transparent;
  }

  .document-pane.translucent .diff-bar,
  .document-pane.translucent .diff-split-head,
  .document-pane.translucent .diff-empty,
  .document-pane.translucent .diff-collapse-row,
  .document-pane.translucent .banner {
    background: color-mix(in srgb, var(--list) 42%, transparent);
  }

  .document-pane.translucent .diff-chip-btn,
  .document-pane.translucent .comment-input {
    background: color-mix(in srgb, var(--reader) 35%, transparent);
  }

  .document-pane.translucent .missing-tag {
    background: color-mix(in srgb, var(--sidebar) 45%, transparent);
  }

  .document-pane.translucent .outline-panel:not(.popover) {
    background: color-mix(in srgb, var(--list) 52%, transparent);
  }

  .prov-bar {
    border-bottom: 1px solid var(--line);
    background: var(--list);
    flex-shrink: 0;
  }

  .document-pane.translucent .prov-bar {
    background: color-mix(in srgb, var(--list) 38%, transparent);
  }

  .prov-summary-btn {
    appearance: none;
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 11px;
    padding: 4px 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    cursor: pointer;
    text-align: left;
  }

  .prov-summary-btn:hover {
    color: var(--text);
  }

  .prov-items {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
  }

  .prov-agent {
    font-weight: 600;
    color: var(--text);
    flex-shrink: 0;
  }

  .prov-meta {
    flex-shrink: 0;
  }

  .prov-mono {
    font-family: var(--mono-font);
  }

  .prov-prompt {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .prov-source {
    flex-shrink: 0;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    font-size: 10px;
    opacity: 0.75;
  }

  .prov-detail {
    padding: 6px 12px 10px;
    border-top: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .prov-full-prompt {
    margin: 0;
    color: var(--text);
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .prov-meta-row {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 11px;
    color: var(--muted);
  }

  .reality-pill-btn {
    appearance: none;
    height: 24px;
    padding: 0 6px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--mono-font);
    font-size: 11px;
    cursor: pointer;
    flex-shrink: 0;
  }

  .reality-pill-btn:hover,
  .reality-pill-btn.active {
    background: var(--selected);
    color: var(--text);
  }

  .reality-pill-btn.has-issues {
    border-color: color-mix(in srgb, #e67e22 50%, var(--line));
    color: #c76b14;
  }

  :global(:root[data-theme="dark"]) .reality-pill-btn.has-issues {
    color: #f5b067;
  }

  .reality-panel {
    width: 268px;
  }

  .reality-header-actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .reality-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .reality-empty,
  .reality-clean,
  .reality-note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.45;
  }

  .reality-counts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }

  .reality-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .reality-item {
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 8px 10px;
    background: var(--list);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .reality-item.sev-outOfRoot,
  .reality-item.sev-missingPath {
    border-left: 3px solid #d94646;
  }

  .reality-item.sev-lineOutOfRange,
  .reality-item.sev-unknownScript {
    border-left: 3px solid #e67e22;
  }

  .reality-item.sev-ambiguousPath,
  .reality-item.sev-unresolvedName,
  .reality-item.sev-unknownSymbol {
    border-left: 3px solid var(--muted);
  }

  .reality-info-details {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .reality-info-summary {
    cursor: pointer;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    user-select: none;
    padding: 4px 2px;
  }

  .reality-info-details[open] .reality-info-summary {
    margin-bottom: 4px;
  }

  .toolbar-overflow-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .toolbar-overflow-menu {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    min-width: 184px;
    padding: 4px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--reader);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.16);
    display: flex;
    flex-direction: column;
    gap: 2px;
    z-index: 40;
  }

  .toolbar-menu-item {
    appearance: none;
    width: 100%;
    height: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    cursor: pointer;
  }

  .toolbar-menu-item:hover:not(:disabled),
  .toolbar-menu-item:focus-visible:not(:disabled) {
    background: var(--selected);
    outline: none;
  }

  .toolbar-menu-item:disabled {
    color: var(--muted);
    opacity: 0.55;
    cursor: default;
  }

  .toolbar-menu-sep {
    height: 1px;
    margin: 4px 4px;
    background: var(--line);
  }

  .reality-item-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .reality-sev {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
    min-width: 0;
  }

  .reality-jump-btn {
    appearance: none;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--reader);
    color: var(--accent);
    font-family: var(--mono-font);
    font-size: 10px;
    padding: 1px 6px;
    cursor: pointer;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .reality-jump-btn:hover {
    background: var(--selected);
  }

  .reality-token {
    font-family: var(--mono-font);
    font-size: 11px;
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .reality-msg,
  .reality-sugg {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    line-height: 1.4;
  }

  .reality-sugg code {
    font-family: var(--mono-font);
    color: var(--text);
  }

  .pane-toolbar {
    height: 40px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 8px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    font-family: var(--ui-font);
  }

  .pane-toolbar.focused {
    background: var(--reader);
  }

  .pane-toolbar-left {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .pane-toolbar-right {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .pane-title-group {
    flex: 1;
    min-width: 64px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px;
  }

  .pane-filename {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dirty-dot {
    width: 6px;
    height: 6px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--accent);
  }

  .missing-tag {
    flex-shrink: 0;
    padding: 0 6px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--sidebar);
    color: var(--muted);
    font-size: 11px;
    line-height: 1;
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
    flex-shrink: 0;
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .icon-btn:active:not(:disabled) {
    opacity: 0.72;
  }

  .icon-btn.active,
  .icon-btn[aria-pressed="true"] {
    background: var(--selected);
  }

  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .drag-grip {
    color: var(--muted);
    cursor: grab;
    touch-action: none;
  }

  .drag-grip:hover {
    color: var(--text);
  }

  .drag-grip:active {
    cursor: grabbing;
  }

  .diff-chip-btn {
    appearance: none;
    height: 24px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--muted);
    border-radius: 6px;
    padding: 0 6px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--mono-font);
    font-size: 11px;
    line-height: 1;
    cursor: pointer;
    flex-shrink: 0;
  }

  .diff-chip-btn:hover,
  .diff-chip-btn.active,
  .diff-chip-btn[aria-pressed="true"] {
    color: var(--text);
    background: var(--selected);
  }

  .diff-chip-count {
    white-space: nowrap;
  }

  .pane-body {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 24px;
    background: var(--reader);
  }

  .pane-body.is-editing {
    overflow: hidden;
    padding: 0;
    display: flex;
    flex-direction: column;
    content-visibility: visible;
  }

  .editor-host-wrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .banner {
    max-width: var(--doc-max-width, 72ch);
    margin: 0 auto 16px;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px;
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.4;
    color: var(--text);
  }

  .editing-banner {
    max-width: none;
    margin: 0;
    border-radius: 0;
    border-width: 0 0 1px 0;
    flex-shrink: 0;
  }

  .banner-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .pane-empty {
    padding: 32px 16px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .muted-text {
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    margin: 0;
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

  .btn-inline {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  /* Document rendering */
  .doc-wrap,
  .doc-body {
    max-width: var(--doc-max-width, 72ch);
    margin: 0 auto;
    min-width: 0;
  }

  .document-pane.maximized .doc-wrap,
  .document-pane.maximized .doc-body {
    max-width: none;
    width: 100%;
    margin: 0;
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
    line-height: var(--doc-line-height, 1.6);
    color: var(--text);
    overflow-wrap: anywhere;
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
    margin: 0 0 var(--doc-paragraph-gap, 16px);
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
    overflow-wrap: anywhere;
  }

  .doc-body :global(pre) {
    background: var(--list);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 12px 16px;
    overflow-x: var(--doc-code-overflow, hidden);
    white-space: var(--doc-code-wrap, pre-wrap);
    overflow-wrap: var(--doc-code-break, anywhere);
    line-height: 1.5;
  }

  .doc-body :global(pre code) {
    background: transparent;
    border: 0;
    padding: 0;
    font-size: 0.85em;
    white-space: var(--doc-code-wrap, pre-wrap);
    overflow-wrap: var(--doc-code-break, anywhere);
  }

  .doc-body :global(table) {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-family: var(--ui-font);
    font-size: 13px;
  }

  .doc-body :global(th),
  .doc-body :global(td) {
    text-align: left;
    padding: 8px 12px;
    border: 1px solid var(--line);
    overflow-wrap: anywhere;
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
    overflow-x: hidden;
  }

  .doc-body :global(.diagram-block svg) {
    max-width: 100%;
    height: auto;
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

  /* Diff view */
  .diff-view {
    width: 100%;
    margin: 0 auto;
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
    flex-wrap: wrap;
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
    flex-wrap: wrap;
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

  .diff-mode-group {
    display: inline-flex;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
    flex-shrink: 0;
  }

  .diff-mode-btn {
    appearance: none;
    border: 0;
    border-right: 1px solid var(--line);
    background: var(--reader);
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 500;
    padding: 4px 8px;
    cursor: pointer;
  }

  .diff-mode-btn:last-child {
    border-right: 0;
  }

  .diff-mode-btn.active {
    background: var(--selected);
    color: var(--text);
    font-weight: 600;
  }

  .section-diff-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .section-diff-summary {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    padding: 0 2px;
  }

  .section-card {
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--reader);
    overflow: hidden;
  }

  .section-card.sec-added {
    border-left: 3px solid #2f855a;
  }

  .section-card.sec-removed {
    border-left: 3px solid #d94646;
  }

  .section-card.sec-moved,
  .section-card.sec-movedAndEdited {
    border-left: 3px solid var(--accent);
  }

  .section-card.sec-edited,
  .section-card.sec-renamed,
  .section-card.sec-rewritten {
    border-left: 3px solid #e67e22;
  }

  .section-card-head {
    appearance: none;
    width: 100%;
    border: 0;
    background: var(--list);
    color: var(--text);
    padding: 8px 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    cursor: pointer;
    font-family: var(--ui-font);
    font-size: 12.5px;
    text-align: left;
  }

  .section-card-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .section-heading-text {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .section-old-heading {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }

  .section-card-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    font-family: var(--mono-font);
    font-size: 11px;
  }

  .section-badge {
    font-family: var(--ui-font);
    font-size: 10px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 4px;
    border: 1px solid var(--line);
    color: var(--muted);
    white-space: nowrap;
  }

  .section-card-body {
    border-top: 1px solid var(--line);
    font-family: var(--mono-font);
    font-size: 12.5px;
    line-height: 1.55;
  }

  .section-unchanged-copy {
    margin: 0;
    padding: 8px 12px;
    font-family: var(--ui-font);
    font-size: 12px;
    color: var(--muted);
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
    padding: 0 8px 0 6px;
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

  /* Review comments panel */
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
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 600;
  }

  .comments-header-actions {
    display: flex;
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
    font-family: var(--ui-font);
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
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .comment-input {
    width: 100%;
    box-sizing: border-box;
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

  .pane-content-row {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }

  .outline-panel {
    width: 200px;
    flex-shrink: 0;
    border-left: 1px solid var(--line);
    background: var(--list);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .outline-panel.popover {
    position: absolute;
    top: 8px;
    right: 8px;
    width: min(220px, calc(100% - 16px));
    max-height: calc(100% - 16px);
    border: 1px solid var(--line);
    border-radius: 8px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.22);
    z-index: 25;
  }

  .outline-header {
    height: 36px;
    padding: 0 8px 0 12px;
    border-bottom: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .outline-title {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .outline-close-btn {
    width: 24px;
    height: 24px;
  }

  .outline-list {
    flex: 1;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .outline-item {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1.4;
    text-align: left;
    padding: 4px 8px;
    border-radius: 6px;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .outline-item:hover {
    background: var(--selected);
    color: var(--text);
  }

  .outline-item.active {
    background: var(--selected);
    color: var(--accent);
    font-weight: 600;
  }

  .pane-footer {
    height: 24px;
    padding: 0 16px;
    border-top: 1px solid var(--line);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-shrink: 0;
    background: var(--reader);
  }

  .document-pane.translucent .pane-footer {
    background: transparent;
  }

  .pane-stats {
    font-family: var(--ui-font);
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .doc-body :global(.internal-md-link) {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  .doc-body :global(.heading-anchor) {
    display: inline;
  }

  .front-matter-box {
    margin: 0 0 16px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    font-family: var(--ui-font);
    font-size: 12px;
  }

  .front-matter-summary {
    padding: 6px 12px;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
    user-select: none;
  }

  .front-matter-pre {
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
    font-family: var(--mono-font);
    font-size: 12px;
    line-height: 1.5;
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .doc-body :global(.markdown-alert) {
    margin: 16px 0;
    padding: 8px 16px;
    border-left: 3px solid var(--muted);
    border-radius: 0 6px 6px 0;
    background: var(--list);
  }

  .doc-body :global(.markdown-alert-title) {
    margin: 0 0 4px;
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .doc-body :global(.markdown-alert-note) {
    border-left-color: var(--accent);
  }

  .doc-body :global(.markdown-alert-tip) {
    border-left-color: #2f855a;
  }

  .doc-body :global(.markdown-alert-important) {
    border-left-color: #7c3aed;
  }

  .doc-body :global(.markdown-alert-warning) {
    border-left-color: #b7791f;
  }

  .doc-body :global(.markdown-alert-caution) {
    border-left-color: #c53030;
  }

  .doc-body :global(.math-block) {
    margin: 16px 0;
    overflow-x: auto;
    text-align: center;
  }

  .doc-body :global(.footnotes) {
    margin-top: 32px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
    font-size: 0.88em;
    color: var(--muted);
  }

  .doc-body :global(input[type="checkbox"][data-task-index]:not(:disabled)) {
    cursor: pointer;
    accent-color: var(--accent);
  }

  @media print {
    .document-pane:not(.focused) {
      display: none !important;
    }

    .pane-toolbar,
    .outline-panel,
    .pane-footer,
    .comments-panel {
      display: none !important;
    }

    .document-pane,
    .pane-body,
    .doc-body {
      background: #ffffff !important;
      color: #111111 !important;
      overflow: visible !important;
      height: auto !important;
      max-height: none !important;
      padding: 0 !important;
    }

    .doc-body :global(h1),
    .doc-body :global(h2),
    .doc-body :global(h3) {
      break-after: avoid;
    }

    .doc-body :global(pre),
    .doc-body :global(table),
    .doc-body :global(.markdown-alert),
    .doc-body :global(.math-block) {
      break-inside: avoid;
    }
  }
</style>
