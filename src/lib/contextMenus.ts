import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { DocFont, LineWidth, SidebarStyle, SortMode } from "./types";

type MenuOpenListener = (open: boolean) => void;

type ContextMenuItemSpec =
  | { kind: "item"; id: string; text: string; enabled: boolean }
  | {
      kind: "check";
      id: string;
      text: string;
      checked: boolean;
      enabled: boolean;
    }
  | { kind: "separator" }
  | { kind: "predefined"; item: "cut" | "copy" | "paste" }
  | { kind: "submenu"; text: string; items: ContextMenuItemSpec[] };

interface ContextMenuActionPayload {
  menuId: string;
  itemId: string;
}

const EDITABLE_SELECTOR =
  'input, textarea, [contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"], .cm-editor, .cm-content';
const MAX_PENDING_MENUS = 4;
const ACTION_CLEANUP_DELAY_MS = 2000;

let openMenuCount = 0;
let nextMenuSeq = 0;
let actionListenerPromise: Promise<UnlistenFn | null> | null = null;
const pendingActions = new Map<string, Map<string, () => void>>();
const menuOpenListeners = new Set<MenuOpenListener>();

function updateOpenMenuCount(delta: 1 | -1): void {
  const wasOpen = openMenuCount > 0;
  openMenuCount = Math.max(0, openMenuCount + delta);
  const isOpen = openMenuCount > 0;
  if (wasOpen !== isOpen) {
    for (const listener of menuOpenListeners) {
      listener(isOpen);
    }
  }
}

export function isNativeMenuOpen(): boolean {
  return openMenuCount > 0;
}

/** Safety reset used by explicit sidebar toggle so a stalled OS menu can never lock UI chrome. */
export function resetNativeMenuOpenState(): void {
  if (openMenuCount === 0) return;
  openMenuCount = 0;
  for (const listener of menuOpenListeners) {
    listener(false);
  }
}

export function subscribeMenuOpen(listener: MenuOpenListener): () => void {
  menuOpenListeners.add(listener);
  return () => {
    menuOpenListeners.delete(listener);
  };
}

function ensureActionListener(): Promise<UnlistenFn | null> {
  if (!actionListenerPromise) {
    actionListenerPromise = listen<ContextMenuActionPayload>(
      "context-menu-action",
      (event) => {
        const { menuId, itemId } = event.payload;
        const actions = pendingActions.get(menuId);
        if (!actions) return;
        pendingActions.delete(menuId);
        const action = actions.get(itemId);
        action?.();
      },
    ).catch(() => {
      actionListenerPromise = null;
      return null;
    });
  }
  return actionListenerPromise;
}

function prunePendingActions(): void {
  while (pendingActions.size >= MAX_PENDING_MENUS) {
    const oldestKey = pendingActions.keys().next().value;
    if (oldestKey === undefined) break;
    pendingActions.delete(oldestKey);
  }
}

class MenuBuilder {
  private readonly actions = new Map<string, () => void>();
  private nextItemSeq = 0;

  private register(action: () => void): string {
    const id = `i_${++this.nextItemSeq}`;
    this.actions.set(id, action);
    return id;
  }

  item(opts: {
    text: string;
    enabled?: boolean;
    action: () => void;
  }): ContextMenuItemSpec {
    return {
      kind: "item",
      id: this.register(opts.action),
      text: opts.text,
      enabled: opts.enabled ?? true,
    };
  }

  checkItem(opts: {
    text: string;
    checked: boolean;
    enabled?: boolean;
    action: () => void;
  }): ContextMenuItemSpec {
    return {
      kind: "check",
      id: this.register(opts.action),
      text: opts.text,
      checked: opts.checked,
      enabled: opts.enabled ?? true,
    };
  }

  separator(): ContextMenuItemSpec {
    return { kind: "separator" };
  }

  predefined(item: "cut" | "copy" | "paste"): ContextMenuItemSpec {
    return { kind: "predefined", item };
  }

  submenu(text: string, items: ContextMenuItemSpec[]): ContextMenuItemSpec {
    return { kind: "submenu", text, items };
  }

  getActions(): Map<string, () => void> {
    return this.actions;
  }
}

function yieldTurn(): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
}

async function createAndPopup(
  build: (f: MenuBuilder) => ContextMenuItemSpec[],
): Promise<void> {
  if (openMenuCount > 0) return;

  const builder = new MenuBuilder();
  const items = build(builder);
  if (items.length === 0) return;

  await ensureActionListener();

  const menuId = String(++nextMenuSeq);
  prunePendingActions();
  pendingActions.set(menuId, builder.getActions());

  updateOpenMenuCount(1);
  try {
    // Let WKWebView finish processing the contextmenu event before AppKit enters
    // modal NSMenu tracking on the main thread.
    await yieldTurn();
    const shown = await invoke<boolean>("show_context_menu", {
      menuId,
      items,
    });
    if (!shown) {
      pendingActions.delete(menuId);
    }
  } catch (err) {
    pendingActions.delete(menuId);
    throw err;
  } finally {
    updateOpenMenuCount(-1);
    setTimeout(() => {
      pendingActions.delete(menuId);
    }, ACTION_CLEANUP_DELAY_MS);
  }
}

function getTargetElement(target: EventTarget | null): Element | null {
  if (target instanceof Element) return target;
  if (target instanceof Node) return target.parentElement;
  return null;
}

function isContentEditableValue(value: string | null): boolean {
  if (value === null) return false;
  const normalized = value.toLowerCase();
  return (
    normalized === "" ||
    normalized === "true" ||
    normalized === "plaintext-only"
  );
}

function isEditableTarget(target: EventTarget | null): boolean {
  const el = getTargetElement(target);
  if (!el) return false;
  if (el.closest("select")) return false;
  if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
    return !el.readOnly && !el.disabled;
  }

  const cmContent = el.closest(".cm-content");
  if (cmContent) {
    return cmContent.getAttribute("contenteditable") !== "false";
  }

  const cmEditor = el.closest(".cm-editor");
  if (cmEditor) {
    const content = cmEditor.querySelector(".cm-content");
    if (content) {
      return content.getAttribute("contenteditable") !== "false";
    }
  }

  const editableAttr = el.closest("[contenteditable]");
  if (editableAttr) {
    return isContentEditableValue(editableAttr.getAttribute("contenteditable"));
  }

  return el.closest(EDITABLE_SELECTOR) !== null;
}

function buildTextEditItems(
  event: MouseEvent,
  f: MenuBuilder,
): ContextMenuItemSpec[] {
  if (isEditableTarget(event.target)) {
    return [
      f.predefined("cut"),
      f.predefined("copy"),
      f.predefined("paste"),
      f.separator(),
    ];
  }

  const selectedText = window.getSelection()?.toString().trim() ?? "";
  if (selectedText.length > 0) {
    return [f.predefined("copy"), f.separator()];
  }

  return [];
}

export interface SidebarMenuOptions {
  sidebarStyle: SidebarStyle;
  autoHideSidebar: boolean;
  drawerPinned: boolean;
  onSelectSidebarStyle: (style: SidebarStyle) => void;
  onToggleAutoHide: (next: boolean) => void;
  onTogglePinned: (next: boolean) => void;
  onAddFolder: () => void;
  onImportProjectsFromFolder?: () => void;
  onMarkAllRead: () => void;
}

export async function showSidebarMenu(
  event: MouseEvent,
  opts: SidebarMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    f.checkItem({
      text: "Classic sidebar (two columns)",
      checked: opts.sidebarStyle === "classic",
      action: () => opts.onSelectSidebarStyle("classic"),
    }),
    f.checkItem({
      text: "Combined drawer",
      checked: opts.sidebarStyle === "combined",
      action: () => opts.onSelectSidebarStyle("combined"),
    }),
    f.separator(),
    f.checkItem({
      text: "Auto-hide sidebar",
      checked: opts.autoHideSidebar,
      action: () => opts.onToggleAutoHide(!opts.autoHideSidebar),
    }),
    f.checkItem({
      text: "Pin sidebar open",
      enabled: opts.autoHideSidebar,
      checked: opts.autoHideSidebar && opts.drawerPinned,
      action: () => opts.onTogglePinned(!opts.drawerPinned),
    }),
    f.separator(),
    f.item({
      text: "Add folder…",
      action: () => opts.onAddFolder(),
    }),
    ...(opts.onImportProjectsFromFolder
      ? [
          f.item({
            text: "Import projects from a folder…",
            action: () => opts.onImportProjectsFromFolder?.(),
          }),
        ]
      : []),
    f.item({
      text: "Mark all read",
      action: () => opts.onMarkAllRead(),
    }),
  ]);
}

export interface ProjectMenuOptions {
  muted: boolean;
  onRevealInFinder: () => void;
  onToggleMute: (next: boolean) => void;
  onRemoveFromApp: () => void;
}

export async function showProjectMenu(
  event: MouseEvent,
  opts: ProjectMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    f.item({
      text: "Reveal in Finder",
      action: () => opts.onRevealInFinder(),
    }),
    f.checkItem({
      text: "Mute",
      checked: opts.muted,
      action: () => opts.onToggleMute(!opts.muted),
    }),
    f.separator(),
    f.item({
      text: "Remove from app",
      action: () => opts.onRemoveFromApp(),
    }),
  ]);
}

export interface FileListMenuOptions {
  selectedCount: number;
  hasOpenPane: boolean;
  isAlreadyOpen: boolean;
  allRead: boolean;
  isPinned?: boolean;
  isArchived?: boolean;
  triageOverride?: "decision" | "fyi" | null;
  sortBy: SortMode;
  onOpen: () => void;
  onOpenBeside: () => void;
  onOpenInSplit: () => void;
  onMarkRead: () => void;
  onMarkUnread: () => void;
  onTogglePinned?: () => void;
  onToggleArchived?: () => void;
  onSetTriage?: (level: "decision" | "fyi" | null) => void;
  onEditTags?: () => void;
  onOpenInEditor: () => void;
  onRevealInFinder: () => void;
  onCopyPath: () => void;
  onSortBy: (mode: SortMode) => void;
}

export async function showFileListMenu(
  event: MouseEvent,
  opts: FileListMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => {
    const items: ContextMenuItemSpec[] = [];

    if (opts.selectedCount >= 2) {
      items.push(
        f.item({
          text: `Open ${opts.selectedCount} in split`,
          action: () => opts.onOpenInSplit(),
        }),
      );
    } else {
      items.push(
        f.item({
          text: "Open",
          action: () => opts.onOpen(),
        }),
      );
      if (opts.hasOpenPane && !opts.isAlreadyOpen) {
        items.push(
          f.item({
            text: "Open beside",
            action: () => opts.onOpenBeside(),
          }),
        );
      }
    }

    items.push(
      f.separator(),
      opts.allRead
        ? f.item({
            text: "Mark unread",
            action: () => opts.onMarkUnread(),
          })
        : f.item({
            text: "Mark read",
            action: () => opts.onMarkRead(),
          }),
      ...(opts.onTogglePinned
        ? [
            f.item({
              text: opts.isPinned ? "Unpin" : "Pin to top",
              action: () => opts.onTogglePinned?.(),
            }),
          ]
        : []),
      ...(opts.onToggleArchived
        ? [
            f.item({
              text: opts.isArchived ? "Unarchive" : "Archive",
              action: () => opts.onToggleArchived?.(),
            }),
          ]
        : []),
      ...(opts.onSetTriage && opts.selectedCount === 1
        ? [
            f.submenu("Triage", [
              f.checkItem({
                text: "Auto",
                checked: !opts.triageOverride,
                action: () => opts.onSetTriage?.(null),
              }),
              f.checkItem({
                text: "Needs decision",
                checked: opts.triageOverride === "decision",
                action: () => opts.onSetTriage?.("decision"),
              }),
              f.checkItem({
                text: "FYI",
                checked: opts.triageOverride === "fyi",
                action: () => opts.onSetTriage?.("fyi"),
              }),
            ]),
          ]
        : []),
      ...(opts.onEditTags && opts.selectedCount === 1
        ? [
            f.item({
              text: "Edit tags…",
              action: () => opts.onEditTags?.(),
            }),
          ]
        : []),
      f.separator(),
      f.item({
        text: "Open in editor",
        action: () => opts.onOpenInEditor(),
      }),
      f.item({
        text: "Reveal in Finder",
        action: () => opts.onRevealInFinder(),
      }),
      f.item({
        text: "Copy path",
        enabled: opts.selectedCount === 1,
        action: () => opts.onCopyPath(),
      }),
      f.separator(),
      f.checkItem({
        text: "Sort by Date",
        checked: opts.sortBy === "date",
        action: () => opts.onSortBy("date"),
      }),
      f.checkItem({
        text: "Sort by Name",
        checked: opts.sortBy === "name",
        action: () => opts.onSortBy("name"),
      }),
    );

    return items;
  });
}

export interface ReaderMenuOptions {
  hasIndexedFile: boolean;
  editMode: boolean;
  jumpLine?: number | null;
  docFont: DocFont;
  lineWidth: LineWidth;
  onToggleEditMode: () => void;
  onEditAtLine?: (line: number) => void;
  onCheckReality?: () => void;
  onOpenVersionHistory: () => void;
  onToggleSerifFont: (next: DocFont) => void;
  onTextSizeLarger: () => void;
  onTextSizeSmaller: () => void;
  onTextSizeReset: () => void;
  onSelectLineWidth: (width: LineWidth) => void;
}

export async function showReaderMenu(
  event: MouseEvent,
  opts: ReaderMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    ...buildTextEditItems(event, f),
    f.checkItem({
      text: "Edit mode",
      checked: opts.editMode,
      enabled: opts.hasIndexedFile,
      action: () => opts.onToggleEditMode(),
    }),
    ...(opts.onEditAtLine && opts.jumpLine && opts.jumpLine > 0 && opts.hasIndexedFile && !opts.editMode
      ? [
          f.item({
            text: `Edit at line ${opts.jumpLine}`,
            action: () => opts.onEditAtLine?.(opts.jumpLine!),
          }),
        ]
      : []),
    ...(opts.onCheckReality && opts.hasIndexedFile
      ? [
          f.item({
            text: "Reality check",
            action: () => opts.onCheckReality?.(),
          }),
        ]
      : []),
    f.item({
      text: "Version history",
      enabled: opts.hasIndexedFile,
      action: () => opts.onOpenVersionHistory(),
    }),
    f.separator(),
    f.checkItem({
      text: "Serif font",
      checked: opts.docFont === "serif",
      action: () =>
        opts.onToggleSerifFont(opts.docFont === "serif" ? "sans" : "serif"),
    }),
    f.submenu("Text size", [
      f.item({
        text: "Larger",
        action: () => opts.onTextSizeLarger(),
      }),
      f.item({
        text: "Smaller",
        action: () => opts.onTextSizeSmaller(),
      }),
      f.item({
        text: "Reset",
        action: () => opts.onTextSizeReset(),
      }),
    ]),
    f.submenu("Line width", [
      f.checkItem({
        text: "60ch",
        checked: opts.lineWidth === 60,
        action: () => opts.onSelectLineWidth(60),
      }),
      f.checkItem({
        text: "72ch",
        checked: opts.lineWidth === 72,
        action: () => opts.onSelectLineWidth(72),
      }),
      f.checkItem({
        text: "84ch",
        checked: opts.lineWidth === 84,
        action: () => opts.onSelectLineWidth(84),
      }),
    ]),
  ]);
}

export interface PaneToolbarMenuOptions {
  sameWidth: boolean;
  showPaneNavigator: boolean;
  paneCount: number;
  onToggleSameWidth: (next: boolean) => void;
  onTogglePaneNavigator: (next: boolean) => void;
  onClosePane: () => void;
  onCloseOthers: () => void;
  onCloseAll?: () => void;
}

export async function showPaneToolbarMenu(
  event: MouseEvent,
  opts: PaneToolbarMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    f.checkItem({
      text: "Same width",
      checked: opts.sameWidth,
      action: () => opts.onToggleSameWidth(!opts.sameWidth),
    }),
    f.checkItem({
      text: "Show pane navigator",
      checked: opts.showPaneNavigator,
      action: () => opts.onTogglePaneNavigator(!opts.showPaneNavigator),
    }),
    f.separator(),
    f.item({
      text: "Close pane",
      action: () => opts.onClosePane(),
    }),
    f.item({
      text: "Close others",
      enabled: opts.paneCount > 1,
      action: () => opts.onCloseOthers(),
    }),
    ...(opts.onCloseAll
      ? [
          f.item({
            text: "Close all",
            enabled: opts.paneCount >= 2,
            action: () => opts.onCloseAll?.(),
          }),
        ]
      : []),
  ]);
}

export interface PaneNavigatorMenuOptions {
  showPaneNavigator: boolean;
  onTogglePaneNavigator: (next: boolean) => void;
}

export async function showPaneNavigatorMenu(
  event: MouseEvent,
  opts: PaneNavigatorMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    f.checkItem({
      text: "Show pane navigator",
      checked: opts.showPaneNavigator,
      action: () => opts.onTogglePaneNavigator(!opts.showPaneNavigator),
    }),
  ]);
}

export interface ShareMenuOptions {
  canExport: boolean;
  onExportHtml: () => void;
  onExportPdf: () => void;
  onPrint: () => void;
  onCopyRichText: () => void;
}

export async function showShareMenu(
  event: MouseEvent,
  opts: ShareMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup((f) => [
    f.item({
      text: "Export HTML…",
      enabled: opts.canExport,
      action: () => opts.onExportHtml(),
    }),
    f.item({
      text: "Export PDF…",
      enabled: opts.canExport,
      action: () => opts.onExportPdf(),
    }),
    f.separator(),
    f.item({
      text: "Print…",
      enabled: opts.canExport,
      action: () => opts.onPrint(),
    }),
    f.item({
      text: "Copy as rich text",
      enabled: opts.canExport,
      action: () => opts.onCopyRichText(),
    }),
  ]);
}
