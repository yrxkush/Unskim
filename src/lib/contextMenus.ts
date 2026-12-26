import {
  CheckMenuItem,
  Menu,
  MenuItem,
  PredefinedMenuItem,
  Submenu,
} from "@tauri-apps/api/menu";
import type {
  CheckMenuItemOptions,
  MenuItemOptions,
  PredefinedMenuItemOptions,
} from "@tauri-apps/api/menu";
import type { DocFont, LineWidth, SortMode } from "./types";

type NativeMenuItem = MenuItem | CheckMenuItem | PredefinedMenuItem | Submenu;
type MenuOpenListener = (open: boolean) => void;

const EDITABLE_SELECTOR =
  'input, textarea, [contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"], .cm-editor, .cm-content';

interface MenuHandles {
  menu: Menu;
  items: NativeMenuItem[];
}

let openMenuCount = 0;
let previousDisposables: MenuHandles[] = [];
let unloadCleanupRegistered = false;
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

export function subscribeMenuOpen(listener: MenuOpenListener): () => void {
  menuOpenListeners.add(listener);
  return () => {
    menuOpenListeners.delete(listener);
  };
}

function closeItems(items: NativeMenuItem[]): Promise<void> {
  return Promise.allSettled(
    items.map((item) => item.close().catch(() => {})),
  ).then(() => {});
}

function disposeHandles(handles: MenuHandles): Promise<void> {
  return handles.menu
    .close()
    .catch(() => {})
    .finally(() => {
      if (handles.items.length > 0) {
        return closeItems(handles.items);
      }
      return undefined;
    });
}

function flushPreviousDisposables(): void {
  if (previousDisposables.length === 0) return;
  const toDispose = previousDisposables;
  previousDisposables = [];
  for (const handles of toDispose) {
    void disposeHandles(handles);
  }
}

function ensureUnloadCleanup(): void {
  if (unloadCleanupRegistered || typeof window === "undefined") return;
  unloadCleanupRegistered = true;
  window.addEventListener("beforeunload", () => {
    flushPreviousDisposables();
  });
}

async function popupAndDispose(
  menu: Menu,
  items: NativeMenuItem[] = [],
): Promise<void> {
  ensureUnloadCleanup();
  flushPreviousDisposables();
  updateOpenMenuCount(1);
  try {
    await menu.popup();
  } finally {
    updateOpenMenuCount(-1);
    previousDisposables.push({ menu, items });
  }
}

async function createAndPopup(
  build: (factory: MenuFactory) => Promise<NativeMenuItem[]>,
): Promise<void> {
  const disposables: NativeMenuItem[] = [];
  let cancelled = false;

  function track<T extends NativeMenuItem>(created: T): T {
    if (cancelled) {
      void created.close().catch(() => {});
    } else {
      disposables.push(created);
    }
    return created;
  }

  const factory: MenuFactory = {
    async item(opts: MenuItemOptions): Promise<MenuItem> {
      return track(await MenuItem.new(opts));
    },
    async checkItem(opts: CheckMenuItemOptions): Promise<CheckMenuItem> {
      return track(await CheckMenuItem.new(opts));
    },
    async predefined(
      opts: PredefinedMenuItemOptions,
    ): Promise<PredefinedMenuItem> {
      return track(await PredefinedMenuItem.new(opts));
    },
    async submenu(
      text: string,
      items: NativeMenuItem[],
    ): Promise<Submenu> {
      return track(await Submenu.new({ text, items }));
    },
  };

  let menu: Menu;
  try {
    const items = await build(factory);
    menu = await Menu.new({ items });
  } catch (err) {
    cancelled = true;
    await closeItems(disposables);
    throw err;
  }

  await popupAndDispose(menu, disposables);
}

interface MenuFactory {
  item: (opts: MenuItemOptions) => Promise<MenuItem>;
  checkItem: (opts: CheckMenuItemOptions) => Promise<CheckMenuItem>;
  predefined: (opts: PredefinedMenuItemOptions) => Promise<PredefinedMenuItem>;
  submenu: (text: string, items: NativeMenuItem[]) => Promise<Submenu>;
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

async function buildTextEditItems(
  event: MouseEvent,
  factory: MenuFactory,
): Promise<PredefinedMenuItem[]> {
  if (isEditableTarget(event.target)) {
    return Promise.all([
      factory.predefined({ item: "Cut" }),
      factory.predefined({ item: "Copy" }),
      factory.predefined({ item: "Paste" }),
      factory.predefined({ item: "Separator" }),
    ]);
  }

  const selectedText = window.getSelection()?.toString().trim() ?? "";
  if (selectedText.length > 0) {
    return Promise.all([
      factory.predefined({ item: "Copy" }),
      factory.predefined({ item: "Separator" }),
    ]);
  }

  return [];
}

export interface SidebarMenuOptions {
  autoHideSidebar: boolean;
  onToggleAutoHide: (next: boolean) => void;
  onAddFolder: () => void;
  onMarkAllRead: () => void;
}

export async function showSidebarMenu(
  event: MouseEvent,
  opts: SidebarMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup(async (f) =>
    Promise.all([
      f.checkItem({
        text: "Auto-hide sidebar",
        checked: opts.autoHideSidebar,
        action: () => opts.onToggleAutoHide(!opts.autoHideSidebar),
      }),
      f.predefined({ item: "Separator" }),
      f.item({
        text: "Add folder…",
        action: () => opts.onAddFolder(),
      }),
      f.item({
        text: "Mark all read",
        action: () => opts.onMarkAllRead(),
      }),
    ]),
  );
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
  await createAndPopup(async (f) =>
    Promise.all([
      f.item({
        text: "Reveal in Finder",
        action: () => opts.onRevealInFinder(),
      }),
      f.checkItem({
        text: "Mute",
        checked: opts.muted,
        action: () => opts.onToggleMute(!opts.muted),
      }),
      f.predefined({ item: "Separator" }),
      f.item({
        text: "Remove from app",
        action: () => opts.onRemoveFromApp(),
      }),
    ]),
  );
}

export interface FileListMenuOptions {
  selectedCount: number;
  hasOpenPane: boolean;
  isAlreadyOpen: boolean;
  allRead: boolean;
  sortBy: SortMode;
  onOpen: () => void;
  onOpenBeside: () => void;
  onOpenInSplit: () => void;
  onMarkRead: () => void;
  onMarkUnread: () => void;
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
  await createAndPopup(async (f) => {
    const items: Array<Promise<NativeMenuItem>> = [];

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
      f.predefined({ item: "Separator" }),
      opts.allRead
        ? f.item({
            text: "Mark unread",
            action: () => opts.onMarkUnread(),
          })
        : f.item({
            text: "Mark read",
            action: () => opts.onMarkRead(),
          }),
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
      f.predefined({ item: "Separator" }),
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

    return Promise.all(items);
  });
}

export interface ReaderMenuOptions {
  hasIndexedFile: boolean;
  editMode: boolean;
  docFont: DocFont;
  lineWidth: LineWidth;
  onToggleEditMode: () => void;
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
  await createAndPopup(async (f) => {
    const [textEditItems, textSizeItems, lineWidthItems, bodyItems] =
      await Promise.all([
        buildTextEditItems(event, f),
        Promise.all([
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
        Promise.all([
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
        Promise.all([
          f.checkItem({
            text: "Edit mode",
            checked: opts.editMode,
            enabled: opts.hasIndexedFile,
            action: () => opts.onToggleEditMode(),
          }),
          f.item({
            text: "Version history",
            enabled: opts.hasIndexedFile,
            action: () => opts.onOpenVersionHistory(),
          }),
          f.predefined({ item: "Separator" }),
          f.checkItem({
            text: "Serif font",
            checked: opts.docFont === "serif",
            action: () =>
              opts.onToggleSerifFont(opts.docFont === "serif" ? "sans" : "serif"),
          }),
        ]),
      ]);

    const [textSizeSubmenu, lineWidthSubmenu] = await Promise.all([
      f.submenu("Text size", textSizeItems),
      f.submenu("Line width", lineWidthItems),
    ]);

    return [...textEditItems, ...bodyItems, textSizeSubmenu, lineWidthSubmenu];
  });
}

export interface PaneToolbarMenuOptions {
  sameWidth: boolean;
  paneCount: number;
  onToggleSameWidth: (next: boolean) => void;
  onClosePane: () => void;
  onCloseOthers: () => void;
}

export async function showPaneToolbarMenu(
  event: MouseEvent,
  opts: PaneToolbarMenuOptions,
): Promise<void> {
  event.preventDefault();
  event.stopPropagation();
  await createAndPopup(async (f) =>
    Promise.all([
      f.checkItem({
        text: "Same width",
        checked: opts.sameWidth,
        action: () => opts.onToggleSameWidth(!opts.sameWidth),
      }),
      f.predefined({ item: "Separator" }),
      f.item({
        text: "Close pane",
        action: () => opts.onClosePane(),
      }),
      f.item({
        text: "Close others",
        enabled: opts.paneCount > 1,
        action: () => opts.onCloseOthers(),
      }),
    ]),
  );
}
