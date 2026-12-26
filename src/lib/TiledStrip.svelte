<script lang="ts" module>
  export type ScrollBodyAttachment = (node: HTMLElement) => () => void;

  export interface TiledHeaderContext<Item, Key extends string | number> {
    item: Item;
    id: Key;
    index: number;
    isActive: boolean;
    isMaximized: boolean;
    isDragging: boolean;
    width: number;
    canReorder: boolean;
    startDragReorder: (event: PointerEvent) => void;
    moveDragReorder: (event: PointerEvent) => void;
    endDragReorder: (event: PointerEvent) => void;
    handleGripKeydown: (event: KeyboardEvent) => void;
  }

  export interface TiledBodyContext<Item, Key extends string | number> {
    item: Item;
    id: Key;
    index: number;
    isActive: boolean;
    isMaximized: boolean;
    width: number;
    attachScrollBody: (id?: Key) => ScrollBodyAttachment;
  }

  export interface TiledMinimizedContext<Item, Key extends string | number> {
    item: Item;
    id: Key;
    index: number;
    isActive: boolean;
  }
</script>

<script lang="ts" generics="T, Id extends string | number">
  import { onMount, untrack } from "svelte";
  import type { Snippet } from "svelte";

  interface Props {
    items: T[];
    getId: (item: T) => Id;
    storageKey?: string;
    sameWidth?: boolean;
    onSameWidthChange?: (next: boolean) => void;
    singleFill?: boolean;
    minWidth?: number;
    defaultWidth?: number;
    maxWidth?: number;
    activeId?: Id | null;
    onFocusItem?: (id: Id) => void;
    minimizedIds?: Id[];
    onToggleMinimize?: (id: Id) => void;
    maximizedId?: Id | null;
    scrollSync?: boolean;
    onReorder?: (ids: Id[]) => void;
    emptyText?: string;
    getAccent?: (item: T) => string | null | undefined;
    getMinimizedLabel?: (item: T) => string | undefined;
    ariaLabel?: string;
    translucent?: boolean;
    header: Snippet<[TiledHeaderContext<T, Id>]>;
    body: Snippet<[TiledBodyContext<T, Id>]>;
    minimizedContent?: Snippet<[TiledMinimizedContext<T, Id>]>;
  }

  let {
    items,
    getId,
    storageKey,
    sameWidth,
    onSameWidthChange,
    singleFill = false,
    minWidth = 320,
    defaultWidth = 336,
    maxWidth = 1200,
    activeId = null,
    onFocusItem,
    minimizedIds = [],
    onToggleMinimize,
    maximizedId = null,
    scrollSync = false,
    onReorder,
    emptyText = "",
    getAccent,
    getMinimizedLabel,
    ariaLabel = "Open cards",
    translucent = false,
    header,
    body,
    minimizedContent,
  }: Props = $props();

  let hydrated = $state(false);
  let loadedStorageKey: string | null = null;
  let lastObservedSameWidthProp: boolean | undefined = undefined;
  let lastScrolledActiveKey: string | null = null;

  let effectiveSameWidth = $state(false);
  let storedSharedWidth = $state<number | null>(null);
  let customWidths = $state<Record<string, number>>({});

  let resizeState = $state<{
    key: string;
    pointerId: number;
    side: "left" | "right";
    startX: number;
    startWidth: number;
  } | null>(null);

  let dragState = $state<{
    id: Id;
    key: string;
    pointerId: number;
  } | null>(null);

  let dragCaptureCleanup: (() => void) | null = null;

  const cardEls = new Map<string, HTMLElement>();
  const scrollBodyEls = new Map<string, HTMLElement>();
  const cardElAttachments = new Map<string, ScrollBodyAttachment>();
  const scrollBodyAttachments = new Map<string, ScrollBodyAttachment>();

  let syncSourceKey: string | null = null;
  let syncTimer: ReturnType<typeof setTimeout> | null = null;

  let resolvedMinWidth = $derived(Math.max(120, Math.round(minWidth)));
  let resolvedMaxWidth = $derived(Math.max(resolvedMinWidth, Math.round(maxWidth)));
  let resolvedDefaultWidth = $derived(clampWidth(defaultWidth));
  let resolvedSharedWidth = $derived(
    clampWidth(storedSharedWidth ?? resolvedDefaultWidth),
  );
  let minimizedKeySet = $derived(new Set(minimizedIds.map((id) => toKey(id))));
  let maxKey = $derived(maximizedId !== null ? toKey(maximizedId) : null);
  let hasActiveMaximize = $derived(
    maxKey !== null && items.some((item) => toKey(getId(item)) === maxKey),
  );
  let isSingleFillActive = $derived(
    singleFill &&
      items.length === 1 &&
      !minimizedKeySet.has(toKey(getId(items[0]))),
  );

  let renderedItems = $derived(
    items.map((item, index) => {
      const id = getId(item);
      const key = toKey(id);
      const isMinimized = minimizedKeySet.has(key);
      const isMaximized = hasActiveMaximize && maxKey === key;
      const isHiddenByMax = hasActiveMaximize && !isMaximized;
      const isFullWidth = isMaximized || isSingleFillActive;
      const isActive = activeId !== null && toKey(activeId) === key;
      const isDragging = dragState?.key === key;
      const width = getWidthForKey(key);
      const accent = getAccent?.(item) ?? null;
      const resizeLabel = getMinimizedLabel?.(item) ?? "card";
      const canReorder = !hasActiveMaximize && items.length >= 2;
      return {
        item,
        id,
        key,
        index,
        isMinimized,
        isMaximized,
        isHiddenByMax,
        isFullWidth,
        isActive,
        isDragging,
        width,
        accent,
        resizeLabel,
        canReorder,
      };
    }),
  );

  function toKey(id: Id): string {
    return String(id);
  }

  function isSafeObjectKey(key: string): boolean {
    return (
      key.length > 0 &&
      key !== "__proto__" &&
      key !== "constructor" &&
      key !== "prototype"
    );
  }

  function clampWidth(val: number): number {
    if (!Number.isFinite(val)) return resolvedMinWidth;
    return Math.min(resolvedMaxWidth, Math.max(resolvedMinWidth, Math.round(val)));
  }

  function getWidthForKey(key: string): number {
    if (effectiveSameWidth) return resolvedSharedWidth;
    if (Object.hasOwn(customWidths, key)) {
      return clampWidth(customWidths[key]);
    }
    return resolvedSharedWidth;
  }

  function loadWidthPrefs(key: string | undefined): void {
    const fallbackSame = sameWidth ?? false;
    let nextSame = fallbackSame;
    let nextShared: number | null = null;
    const nextCustom: Record<string, number> = {};
    let hadStoredSame = false;

    if (key) {
      try {
        const raw = localStorage.getItem(key);
        if (raw) {
          const parsed = JSON.parse(raw) as Partial<{
            sameWidth: unknown;
            sharedWidth: unknown;
            customWidths: unknown;
          }>;
          if (typeof parsed.sameWidth === "boolean") {
            nextSame = parsed.sameWidth;
            hadStoredSame = true;
          }
          if (typeof parsed.sharedWidth === "number") {
            nextShared = clampWidth(parsed.sharedWidth);
          }
          if (
            parsed.customWidths &&
            typeof parsed.customWidths === "object" &&
            !Array.isArray(parsed.customWidths)
          ) {
            for (const [entryKey, val] of Object.entries(parsed.customWidths)) {
              if (isSafeObjectKey(entryKey) && typeof val === "number") {
                nextCustom[entryKey] = clampWidth(val);
              }
            }
          }
        }
      } catch {
        // Ignore corrupt persisted widths and keep defaults.
      }
    }

    effectiveSameWidth = nextSame;
    storedSharedWidth = nextShared;
    customWidths = nextCustom;
    loadedStorageKey = key ?? null;
    lastObservedSameWidthProp = sameWidth;
    hydrated = true;

    if (hadStoredSame && sameWidth !== undefined && nextSame !== sameWidth) {
      onSameWidthChange?.(nextSame);
    }
  }

  function saveWidthPrefs(): void {
    if (!storageKey) return;
    try {
      const serialized: Record<string, number> = {};
      for (const [entryKey, val] of Object.entries(customWidths)) {
        if (isSafeObjectKey(entryKey) && typeof val === "number") {
          serialized[entryKey] = clampWidth(val);
        }
      }
      localStorage.setItem(
        storageKey,
        JSON.stringify({
          sameWidth: effectiveSameWidth,
          sharedWidth: resolvedSharedWidth,
          customWidths: serialized,
        }),
      );
    } catch {
      // Ignore storage quota errors.
    }
  }

  function applySameWidth(next: boolean): void {
    if (next) {
      const activeKey = activeId !== null ? toKey(activeId) : null;
      const hasActiveInItems =
        activeKey !== null &&
        items.some((item) => toKey(getId(item)) === activeKey);
      const targetKey = hasActiveInItems
        ? activeKey
        : items.length > 0
          ? toKey(getId(items[0]))
          : null;
      const targetWidth =
        targetKey !== null ? getWidthForKey(targetKey) : resolvedSharedWidth;
      storedSharedWidth = clampWidth(targetWidth);
      customWidths = {};
      effectiveSameWidth = true;
    } else {
      const nextCustom: Record<string, number> = { ...customWidths };
      for (const item of items) {
        const key = toKey(getId(item));
        if (isSafeObjectKey(key)) {
          nextCustom[key] = resolvedSharedWidth;
        }
      }
      customWidths = nextCustom;
      effectiveSameWidth = false;
    }
    saveWidthPrefs();
  }

  function resetWidthForKey(key: string): void {
    if (effectiveSameWidth) {
      storedSharedWidth = resolvedDefaultWidth;
      customWidths = {};
    } else {
      const next = { ...customWidths };
      delete next[key];
      customWidths = next;
    }
    saveWidthPrefs();
  }

  function prefersReducedMotion(): boolean {
    return (
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  }

  function scrollCardIntoView(key: string): void {
    const el = cardEls.get(key);
    if (!el) return;
    el.scrollIntoView({
      inline: "nearest",
      block: "nearest",
      behavior: prefersReducedMotion() ? "auto" : "smooth",
    });
  }

  export function focusItem(id: Id): void {
    const key = toKey(id);
    lastScrolledActiveKey = key;
    scrollCardIntoView(key);
  }

  export function getScrollBody(id: Id): HTMLElement | null {
    return scrollBodyEls.get(toKey(id)) ?? null;
  }

  export function copyWidth(fromId: Id, toId: Id): void {
    if (effectiveSameWidth) return;
    const fromKey = toKey(fromId);
    const toKeyVal = toKey(toId);
    if (!isSafeObjectKey(toKeyVal) || !Object.hasOwn(customWidths, fromKey)) {
      return;
    }
    customWidths = { ...customWidths, [toKeyVal]: clampWidth(customWidths[fromKey]) };
    saveWidthPrefs();
  }

  function getCardElAttachment(key: string): ScrollBodyAttachment {
    const cached = cardElAttachments.get(key);
    if (cached) return cached;
    const attachment: ScrollBodyAttachment = (node: HTMLElement) => {
      cardEls.set(key, node);
      return () => {
        if (cardEls.get(key) === node) {
          cardEls.delete(key);
        }
      };
    };
    cardElAttachments.set(key, attachment);
    return attachment;
  }

  function releaseSyncSourceSoon(): void {
    if (syncTimer !== null) clearTimeout(syncTimer);
    syncTimer = setTimeout(() => {
      syncSourceKey = null;
      syncTimer = null;
    }, 60);
  }

  function handleUserScrollIntent(key: string): void {
    if (syncSourceKey !== null && syncSourceKey !== key) {
      if (syncTimer !== null) {
        clearTimeout(syncTimer);
        syncTimer = null;
      }
      syncSourceKey = null;
    }
  }

  function handleBodyScroll(key: string, sourceEl: HTMLElement): void {
    if (!scrollSync) return;
    if (syncSourceKey !== null && syncSourceKey !== key) return;

    syncSourceKey = key;
    const targetTop = sourceEl.scrollTop;

    for (const [otherKey, otherEl] of scrollBodyEls.entries()) {
      if (otherKey === key) continue;
      if (minimizedKeySet.has(otherKey)) continue;
      if (hasActiveMaximize && maxKey !== otherKey) continue;
      const maxTop = Math.max(0, otherEl.scrollHeight - otherEl.clientHeight);
      const clampedTop = Math.min(targetTop, maxTop);
      if (Math.abs(otherEl.scrollTop - clampedTop) > 1) {
        otherEl.scrollTop = clampedTop;
      }
    }

    releaseSyncSourceSoon();
  }

  function getScrollBodyAttachment(key: string): ScrollBodyAttachment {
    const cached = scrollBodyAttachments.get(key);
    if (cached) return cached;
    const attachment: ScrollBodyAttachment = (node: HTMLElement) => {
      scrollBodyEls.set(key, node);
      const onIntent = () => handleUserScrollIntent(key);
      const onScroll = () => handleBodyScroll(key, node);
      node.addEventListener("wheel", onIntent, { passive: true });
      node.addEventListener("pointerdown", onIntent, { passive: true });
      node.addEventListener("touchstart", onIntent, { passive: true });
      node.addEventListener("scroll", onScroll, { passive: true });
      return () => {
        node.removeEventListener("wheel", onIntent);
        node.removeEventListener("pointerdown", onIntent);
        node.removeEventListener("touchstart", onIntent);
        node.removeEventListener("scroll", onScroll);
        if (scrollBodyEls.get(key) === node) {
          scrollBodyEls.delete(key);
        }
      };
    };
    scrollBodyAttachments.set(key, attachment);
    return attachment;
  }

  function makeAttachScrollBody(defaultKey: string) {
    return (overrideId?: Id): ScrollBodyAttachment => {
      const targetKey = overrideId !== undefined ? toKey(overrideId) : defaultKey;
      return getScrollBodyAttachment(targetKey);
    };
  }

  function clearDragCaptureListener(): void {
    if (dragCaptureCleanup) {
      dragCaptureCleanup();
      dragCaptureCleanup = null;
    }
  }

  function startDragReorder(id: Id, key: string, event: PointerEvent): void {
    if (event.button !== 0 || hasActiveMaximize || items.length < 2) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget as HTMLElement;
    clearDragCaptureListener();
    const pointerId = event.pointerId;
    handle.setPointerCapture(pointerId);
    const onLostCapture = (lostEvent: PointerEvent) => {
      if (dragState && lostEvent.pointerId === dragState.pointerId) {
        dragState = null;
      }
      clearDragCaptureListener();
    };
    handle.addEventListener("lostpointercapture", onLostCapture);
    dragCaptureCleanup = () => {
      handle.removeEventListener("lostpointercapture", onLostCapture);
    };
    onFocusItem?.(id);
    dragState = { id, key, pointerId };
  }

  function moveDragReorder(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    const draggingId = dragState.id;
    const pointerX = event.clientX;
    const ids = items.map((item) => getId(item));
    const currentIdx = ids.indexOf(draggingId);
    if (currentIdx === -1) return;

    let targetIdx = currentIdx;
    for (let i = 0; i < ids.length; i++) {
      const id = ids[i];
      if (id === draggingId) continue;
      const el = cardEls.get(toKey(id));
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      const midX = rect.left + rect.width / 2;
      if (i < currentIdx && pointerX < midX) {
        targetIdx = i;
        break;
      }
      if (i > currentIdx && pointerX > midX) {
        targetIdx = i;
      }
    }

    if (targetIdx !== currentIdx) {
      const next = [...ids];
      const [moved] = next.splice(currentIdx, 1);
      next.splice(targetIdx, 0, moved);
      onReorder?.(next);
    }
  }

  function endDragReorder(event: PointerEvent): void {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    clearDragCaptureListener();
    const handle = event.currentTarget as HTMLElement;
    if (handle.hasPointerCapture(event.pointerId)) {
      handle.releasePointerCapture(event.pointerId);
    }
    dragState = null;
  }

  function handleGripKeydown(id: Id, event: KeyboardEvent): void {
    if (
      !event.altKey ||
      (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const ids = items.map((item) => getId(item));
    const curIdx = ids.indexOf(id);
    const nextIdx =
      event.key === "ArrowLeft"
        ? Math.max(0, curIdx - 1)
        : Math.min(ids.length - 1, curIdx + 1);
    if (curIdx === -1 || nextIdx === curIdx) return;
    const next = [...ids];
    const [moved] = next.splice(curIdx, 1);
    next.splice(nextIdx, 0, moved);
    onReorder?.(next);
  }

  function startResize(
    id: Id,
    key: string,
    side: "left" | "right",
    event: PointerEvent,
  ): void {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    onFocusItem?.(id);
    resizeState = {
      key,
      pointerId: event.pointerId,
      side,
      startX: event.clientX,
      startWidth: getWidthForKey(key),
    };
  }

  function moveResize(event: PointerEvent): void {
    if (!resizeState || event.pointerId !== resizeState.pointerId) return;
    const rawDelta = event.clientX - resizeState.startX;
    const delta = resizeState.side === "right" ? rawDelta : -rawDelta;
    const clamped = clampWidth(resizeState.startWidth + delta);
    if (effectiveSameWidth) {
      storedSharedWidth = clamped;
      customWidths = {};
    } else if (isSafeObjectKey(resizeState.key)) {
      customWidths = { ...customWidths, [resizeState.key]: clamped };
    }
  }

  function endResize(event: PointerEvent): void {
    if (!resizeState || event.pointerId !== resizeState.pointerId) return;
    const handle = event.currentTarget as HTMLElement;
    if (handle.hasPointerCapture(event.pointerId)) {
      handle.releasePointerCapture(event.pointerId);
    }
    resizeState = null;
    saveWidthPrefs();
  }

  function handleResizeKeydown(
    key: string,
    side: "left" | "right",
    event: KeyboardEvent,
  ): void {
    if (event.key === "Enter" || event.key === "Home") {
      event.preventDefault();
      event.stopPropagation();
      resetWidthForKey(key);
      return;
    }
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    event.stopPropagation();
    const step = event.shiftKey ? 40 : 16;
    const dir =
      side === "right"
        ? event.key === "ArrowRight"
          ? 1
          : -1
        : event.key === "ArrowLeft"
          ? 1
          : -1;
    const next = clampWidth(getWidthForKey(key) + dir * step);
    if (effectiveSameWidth) {
      storedSharedWidth = next;
      customWidths = {};
    } else if (isSafeObjectKey(key)) {
      customWidths = { ...customWidths, [key]: next };
    }
    saveWidthPrefs();
  }

  $effect(() => {
    const nextKey = storageKey ?? null;
    if (!hydrated || nextKey !== loadedStorageKey) {
      untrack(() => loadWidthPrefs(storageKey));
    }
  });

  $effect(() => {
    const liveKeys = new Set(items.map((item) => toKey(getId(item))));
    const drag = dragState;
    if (drag) {
      const isInvalid =
        !liveKeys.has(drag.key) ||
        minimizedKeySet.has(drag.key) ||
        hasActiveMaximize ||
        items.length < 2 ||
        isSingleFillActive;
      if (isInvalid) {
        clearDragCaptureListener();
        dragState = null;
      }
    }
    const resize = resizeState;
    if (resize) {
      const isInvalid =
        !liveKeys.has(resize.key) ||
        minimizedKeySet.has(resize.key) ||
        hasActiveMaximize ||
        isSingleFillActive;
      if (isInvalid) {
        resizeState = null;
        untrack(() => saveWidthPrefs());
      }
    }
  });

  $effect(() => {
    if (!hydrated) return;
    if (sameWidth === undefined) {
      lastObservedSameWidthProp = undefined;
      return;
    }
    if (sameWidth === lastObservedSameWidthProp) return;
    lastObservedSameWidthProp = sameWidth;
    if (sameWidth !== effectiveSameWidth) {
      applySameWidth(sameWidth);
    }
  });

  $effect(() => {
    if (activeId === null) {
      lastScrolledActiveKey = null;
      return;
    }
    const key = toKey(activeId);
    if (key === lastScrolledActiveKey) return;
    if (dragState !== null || resizeState !== null) return;
    if (!items.some((item) => toKey(getId(item)) === key)) return;
    lastScrolledActiveKey = key;
    scrollCardIntoView(key);
  });

  $effect(() => {
    const liveKeys = new Set(items.map((item) => toKey(getId(item))));
    for (const key of cardElAttachments.keys()) {
      if (!liveKeys.has(key)) cardElAttachments.delete(key);
    }
    for (const key of scrollBodyAttachments.keys()) {
      if (!liveKeys.has(key)) scrollBodyAttachments.delete(key);
    }
  });

  onMount(() => {
    return () => {
      clearDragCaptureListener();
      if (syncTimer !== null) {
        clearTimeout(syncTimer);
        syncTimer = null;
      }
      cardElAttachments.clear();
      scrollBodyAttachments.clear();
    };
  });
</script>

<div
  class={[
    "cards-stage",
    translucent && "translucent",
    resizeState !== null && "is-resizing",
    dragState !== null && "is-dragging",
  ]}
  role="region"
  aria-label={ariaLabel}
>
  {#if items.length === 0}
    <div class="stage-empty">
      <p class="stage-empty-text">{emptyText}</p>
    </div>
  {:else}
    <div
      class={[
        "cards-row",
        (hasActiveMaximize || isSingleFillActive) && "cards-row-fill",
      ]}
    >
      {#each renderedItems as entry (entry.id)}
        {#if entry.isMinimized && !entry.isHiddenByMax}
          <button
            type="button"
            class={["card-minimized", entry.accent !== null && "has-accent"]}
            style:--card-accent={entry.accent ?? undefined}
            aria-label={getMinimizedLabel?.(entry.item)}
            data-tooltip={getMinimizedLabel ? "" : undefined}
            {@attach getCardElAttachment(entry.key)}
            onclick={() => onToggleMinimize?.(entry.id)}
          >
            {#if minimizedContent}
              {@render minimizedContent({
                item: entry.item,
                id: entry.id,
                index: entry.index,
                isActive: entry.isActive,
              })}
            {/if}
          </button>
        {:else}
          <article
            class={[
              "tiled-card",
              entry.accent !== null && "has-accent",
              entry.isActive && "card-active",
              entry.isFullWidth && "card-fill",
              entry.isHiddenByMax && "card-hidden",
              entry.isDragging && "card-dragging",
            ]}
            data-active={entry.isActive ? "true" : "false"}
            style:--card-accent={entry.accent ?? undefined}
            style:width={entry.isFullWidth ? undefined : `${entry.width}px`}
            style:min-width={entry.isFullWidth ? undefined : `${resolvedMinWidth}px`}
            {@attach getCardElAttachment(entry.key)}
            onpointerdown={() => onFocusItem?.(entry.id)}
          >
            {@render header({
              item: entry.item,
              id: entry.id,
              index: entry.index,
              isActive: entry.isActive,
              isMaximized: entry.isMaximized,
              isDragging: entry.isDragging,
              width: entry.width,
              canReorder: entry.canReorder,
              startDragReorder: (event) => startDragReorder(entry.id, entry.key, event),
              moveDragReorder,
              endDragReorder,
              handleGripKeydown: (event) => handleGripKeydown(entry.id, event),
            })}

            {@render body({
              item: entry.item,
              id: entry.id,
              index: entry.index,
              isActive: entry.isActive,
              isMaximized: entry.isMaximized,
              width: entry.width,
              attachScrollBody: makeAttachScrollBody(entry.key),
            })}

            {#if !entry.isFullWidth}
              <div
                class={[
                  "resize-handle resize-handle-left",
                  resizeState?.key === entry.key &&
                    resizeState.side === "left" &&
                    "active",
                ]}
                role="slider"
                aria-orientation="vertical"
                aria-label={`Resize ${entry.resizeLabel} left edge`}
                aria-valuenow={entry.width}
                aria-valuemin={resolvedMinWidth}
                aria-valuemax={resolvedMaxWidth}
                tabindex="0"
                onpointerdown={(event) => startResize(entry.id, entry.key, "left", event)}
                onpointermove={moveResize}
                onpointerup={endResize}
                onpointercancel={endResize}
                onlostpointercapture={endResize}
                ondblclick={() => resetWidthForKey(entry.key)}
                onkeydown={(event) => handleResizeKeydown(entry.key, "left", event)}
              ></div>
              <div
                class={[
                  "resize-handle resize-handle-right",
                  resizeState?.key === entry.key &&
                    resizeState.side === "right" &&
                    "active",
                ]}
                role="slider"
                aria-orientation="vertical"
                aria-label={`Resize ${entry.resizeLabel} right edge`}
                aria-valuenow={entry.width}
                aria-valuemin={resolvedMinWidth}
                aria-valuemax={resolvedMaxWidth}
                tabindex="0"
                onpointerdown={(event) => startResize(entry.id, entry.key, "right", event)}
                onpointermove={moveResize}
                onpointerup={endResize}
                onpointercancel={endResize}
                onlostpointercapture={endResize}
                ondblclick={() => resetWidthForKey(entry.key)}
                onkeydown={(event) => handleResizeKeydown(entry.key, "right", event)}
              ></div>
            {/if}
          </article>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .cards-stage {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-x: auto;
    overflow-y: hidden;
    padding: 8px;
    background: var(--sidebar);
    -webkit-overflow-scrolling: touch;
    overscroll-behavior-x: contain;
  }

  .cards-stage.translucent {
    background: transparent;
  }

  .cards-stage.translucent .stage-empty,
  .cards-stage.translucent .tiled-card {
    background: transparent;
  }

  .cards-stage.translucent .card-minimized {
    background: color-mix(in srgb, var(--reader) 28%, transparent);
  }

  .cards-stage.translucent .card-minimized:hover {
    background: color-mix(in srgb, var(--selected) 45%, transparent);
  }

  .cards-stage.is-resizing {
    cursor: col-resize;
    user-select: none;
  }

  .cards-stage.is-dragging {
    cursor: grabbing;
    user-select: none;
  }

  .stage-empty {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    background: var(--reader);
    border: 1px solid var(--line);
  }

  .stage-empty-text {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }

  .cards-row {
    display: flex;
    align-items: stretch;
    gap: 8px;
    height: 100%;
    min-width: min-content;
  }

  .cards-row.cards-row-fill {
    min-width: 0;
    width: 100%;
  }

  .card-minimized {
    appearance: none;
    width: 36px;
    height: 100%;
    flex-shrink: 0;
    padding: 12px 4px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    cursor: pointer;
    font-family: var(--mono-font);
    font-size: 12px;
    font-weight: 600;
  }

  .card-minimized.has-accent {
    border-top: 3px solid var(--card-accent);
  }

  .card-minimized:hover {
    background: var(--list);
  }

  .tiled-card {
    position: relative;
    height: 100%;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--reader);
    overflow: hidden;
  }

  .tiled-card.has-accent {
    border-top: 3px solid var(--card-accent);
  }

  .tiled-card.has-accent.card-active {
    border-color: var(--card-accent);
  }

  .tiled-card.card-dragging {
    opacity: 0.72;
  }

  .tiled-card.card-fill {
    flex: 1;
    width: auto;
    min-width: 0;
    height: 100%;
  }

  .tiled-card.card-hidden {
    display: none;
  }

  .resize-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
    background: transparent;
    touch-action: none;
    z-index: 4;
  }

  .resize-handle-left {
    left: 0;
  }

  .resize-handle-right {
    right: 0;
  }

  .resize-handle::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: transparent;
    transition: background-color 120ms ease;
  }

  .resize-handle-left::after {
    left: 0;
  }

  .resize-handle-right::after {
    right: 0;
  }

  .resize-handle:hover::after,
  .resize-handle.active::after,
  .resize-handle:focus-visible::after {
    background: var(--accent);
  }

  .resize-handle:focus-visible {
    outline: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .resize-handle::after {
      transition: none;
    }
  }
</style>
