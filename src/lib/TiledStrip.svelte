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
    isInRenderWindow: boolean;
    attachScrollBody: (id?: Key) => ScrollBodyAttachment;
  }

  export interface TiledMinimizedContext<Item, Key extends string | number> {
    item: Item;
    id: Key;
    index: number;
    isActive: boolean;
  }

  export interface DragProxyInfo {
    title: string;
    subtitle?: string;
    lines?: string[];
    accent?: string | null;
  }
</script>

<script lang="ts" generics="T, Id extends string | number">
  import { flushSync, onMount, tick, untrack } from "svelte";
  import type { Snippet } from "svelte";
  import type { TransitionConfig } from "svelte/transition";
  import { motionDuration, motionEase } from "$lib/motion";
  import {
    DRAG_HYSTERESIS_PX,
    SPRING_DROP,
    SPRING_LIFT,
    SPRING_NEIGHBOUR,
    SPRING_SHEET,
    VelocityTracker,
    isSpringSettled,
    prefersReducedMotion,
    scheduleSpringTask,
    snapSpring,
    stepSpring,
    type Spring,
  } from "$lib/spring";
  import { buildTranslateSpringKeyframes } from "$lib/springKeyframes";

  const AUTO_SCROLL_EDGE_PX = 64;
  const AUTO_SCROLL_MAX_PX = 16;

  interface Props {
    items: T[];
    getId: (item: T) => Id;
    storageKey?: string;
    sameWidth?: boolean;
    onSameWidthChange?: (next: boolean) => void;
    singleFill?: boolean;
    centerPadding?: boolean;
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
    getDragProxyInfo?: (item: T) => DragProxyInfo;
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
    centerPadding = false,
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
    getDragProxyInfo,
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

  let dragActive = $state(false);
  let dragKey = $state<string | null>(null);
  let proxyView = $state<{
    title: string;
    subtitle: string;
    lines: string[];
    accent: string | null;
    width: number;
    height: number;
  } | null>(null);

  let stageEl = $state<HTMLDivElement | null>(null);
  let rowEl = $state<HTMLDivElement | null>(null);
  let proxyEl = $state<HTMLDivElement | null>(null);
  let proxyShadowEl = $state<HTMLDivElement | null>(null);

  interface CardSnap {
    id: Id;
    key: string;
    el: HTMLElement;
    docLeft: number;
    top: number;
    width: number;
    height: number;
  }

  interface ActiveDrag {
    phase: "dragging" | "settling";
    cancelled: boolean;
    id: Id;
    key: string;
    pointerId: number;
    originalOrder: Id[];
    originalKeys: string[];
    virtualOrder: string[];
    snaps: Map<string, CardSnap>;
    targetDocLefts: Map<string, number>;
    neighborSprings: Map<string, Spring>;
    gapPx: number;
    rowStartDocLeft: number;
    stageLeft: number;
    stageRight: number;
    maxScrollLeft: number;
    currentScrollLeft: number;
    grabOffsetX: number;
    grabOffsetY: number;
    pointerClientX: number;
    pointerClientY: number;
    proxyX: number;
    proxyY: number;
    proxyXSpring: Spring;
    proxyYSpring: Spring;
    scaleSpring: Spring;
    shadowSpring: Spring;
    velocity: VelocityTracker;
    reduced: boolean;
    settleAnimations: Animation[];
    settleToken: number;
  }

  let activeDrag: ActiveDrag | null = null;
  let dragWindowCleanup: (() => void) | null = null;
  let dragEscapeCleanup: (() => void) | null = null;
  let stopDragLoop: (() => void) | null = null;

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
  let renderedMaxKey = $state<string | null>(null);
  let maxAnimToken = 0;
  let maxAnimations: Animation[] = [];
  let preMaxScrollLeft: number | null = null;
  let hasActiveMaximize = $derived(
    renderedMaxKey !== null &&
      items.some((item) => toKey(getId(item)) === renderedMaxKey),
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
      const isMaximized = hasActiveMaximize && renderedMaxKey === key;
      const isHiddenByMax = hasActiveMaximize && !isMaximized;
      const isFullWidth = isMaximized || isSingleFillActive;
      const isActive = activeId !== null && toKey(activeId) === key;
      const isDragging = dragKey === key;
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

  let stageScrollLeft = $state(0);
  let stageClientWidth = $state(1200);
  let scrollSpring: Spring = { x: 0, v: 0 };
  let scrollSpringTarget = 0;
  let stopScrollLoop: (() => void) | null = null;

  let stripPads = $derived.by(() => {
    if (
      !centerPadding ||
      hasActiveMaximize ||
      isSingleFillActive ||
      renderedItems.length === 0
    ) {
      return { start: 0, end: 0 };
    }
    const first = renderedItems[0];
    const last = renderedItems[renderedItems.length - 1];
    const firstW = first.isMinimized ? 36 : first.width;
    const lastW = last.isMinimized ? 36 : last.width;
    return {
      start: Math.max(0, Math.round((stageClientWidth - firstW) / 2 - 8)),
      end: Math.max(0, Math.round((stageClientWidth - lastW) / 2 - 8)),
    };
  });

  function stopScrollSpring(): void {
    if (stopScrollLoop) {
      stopScrollLoop();
      stopScrollLoop = null;
    }
  }

  function computeCenteredScrollLeft(key: string): number | null {
    if (!stageEl) return null;
    const idx = renderedItems.findIndex((entry) => entry.key === key);
    if (idx === -1) return null;
    const clientW = stageEl.clientWidth || stageClientWidth;
    if (clientW <= 0) return null;
    let cursor = 8 + stripPads.start;
    let targetLeft = cursor;
    let targetW = 0;
    for (let i = 0; i < renderedItems.length; i++) {
      const w = renderedItems[i].isMinimized ? 36 : renderedItems[i].width;
      if (i === idx) {
        targetLeft = cursor;
        targetW = w;
      }
      cursor += w + 8;
    }
    const expectedScrollWidth = cursor - 8 + stripPads.end + 8;
    const maxScroll = Math.max(
      0,
      Math.max(stageEl.scrollWidth, expectedScrollWidth) - clientW,
    );
    const center = targetLeft + targetW / 2;
    return Math.max(0, Math.min(maxScroll, Math.round(center - clientW / 2)));
  }

  function scrollCardIntoView(key: string, instant = false): void {
    if (!stageEl || hasActiveMaximize || isSingleFillActive) return;
    if (!centerPadding) {
      const el = cardEls.get(key);
      if (!el) return;
      el.scrollIntoView({
        inline: "nearest",
        block: "nearest",
        behavior: instant || prefersReducedMotion() ? "auto" : "smooth",
      });
      return;
    }
    const target = computeCenteredScrollLeft(key);
    if (target === null) return;
    if (instant || prefersReducedMotion()) {
      stopScrollSpring();
      stageEl.scrollLeft = target;
      stageScrollLeft = target;
      scrollSpring = { x: target, v: 0 };
      scrollSpringTarget = target;
      return;
    }
    // Redirect smoothly mid-way using critically damped spring (bounce = 0, no overshoot).
    scrollSpringTarget = target;
    if (stopScrollLoop) return;
    scrollSpring = { x: stageEl.scrollLeft, v: 0 };
    stopScrollLoop = scheduleSpringTask((dt) => {
      if (!stageEl) {
        stopScrollLoop = null;
        return false;
      }
      stepSpring(scrollSpring, scrollSpringTarget, 0.28, 0, dt);
      if (isSpringSettled(scrollSpring, scrollSpringTarget, 0.5, 2)) {
        stageEl.scrollLeft = scrollSpringTarget;
        stageScrollLeft = scrollSpringTarget;
        scrollSpring = { x: scrollSpringTarget, v: 0 };
        stopScrollLoop = null;
        return false;
      }
      const next = Math.max(0, scrollSpring.x);
      stageEl.scrollLeft = next;
      stageScrollLeft = next;
      return true;
    });
  }

  function cancelMaxAnimations(): void {
    maxAnimToken += 1;
    for (const anim of maxAnimations) {
      try {
        anim.cancel();
      } catch {
        // Ignore finished animations.
      }
    }
    maxAnimations = [];
  }

  function paneTransition(_node: Element): TransitionConfig {
    const duration = motionDuration();
    return {
      duration,
      easing: motionEase,
      // Opacity + translate only (never scale text).
      css: (t) => `opacity: ${t}; transform: translate3d(0, ${(1 - t) * 10}px, 0);`,
    };
  }

  // FLIP transform springs for minimise/restore (keeps the toggled pane's centre pinned while neighbours close the gap).
  const flipSprings = new Map<string, Spring>();
  let stopFlipLoop: (() => void) | null = null;
  let lastMinimizedSig = "";
  let prevMinimizedKeys = new Set<string>();

  function kickFlipLoop(): void {
    if (stopFlipLoop) return;
    stopFlipLoop = scheduleSpringTask((dt) => {
      let anyActive = false;
      for (const [key, spring] of flipSprings) {
        const el = cardEls.get(key);
        if (!el) {
          flipSprings.delete(key);
          continue;
        }
        stepSpring(
          spring,
          0,
          SPRING_SHEET.response,
          SPRING_SHEET.bounce,
          dt,
        );
        if (isSpringSettled(spring, 0)) {
          el.style.transform = "";
          flipSprings.delete(key);
        } else {
          el.style.transform = `translate3d(${spring.x.toFixed(2)}px, 0, 0)`;
          anyActive = true;
        }
      }
      if (!anyActive) {
        stopFlipLoop = null;
      }
      return anyActive;
    });
  }

  $effect.pre(() => {
    const sig = minimizedIds.map((id) => toKey(id)).join("\0");
    if (sig === lastMinimizedSig) return;
    const isInitial = lastMinimizedSig === "";
    const oldSet = prevMinimizedKeys;
    const newSet = new Set(minimizedIds.map((id) => toKey(id)));
    lastMinimizedSig = sig;
    prevMinimizedKeys = newSet;
    if (isInitial || prefersReducedMotion() || activeDrag !== null) return;

    const prevRects = new Map<string, { left: number; center: number }>();
    for (const [key, el] of cardEls) {
      const r = el.getBoundingClientRect();
      prevRects.set(key, { left: r.left, center: r.left + r.width / 2 });
    }
    void tick().then(() => {
      let started = false;
      for (const [key, prev] of prevRects) {
        const el = cardEls.get(key);
        if (!el) continue;
        const r = el.getBoundingClientRect();
        const toggled = oldSet.has(key) !== newSet.has(key);
        const dx = toggled
          ? prev.center - (r.left + r.width / 2)
          : prev.left - r.left;
        const existing = flipSprings.get(key);
        if (Math.abs(dx) < 0.5 && !existing) continue;
        const spring: Spring = existing
          ? { x: existing.x + dx, v: existing.v }
          : { x: dx, v: 0 };
        flipSprings.set(key, spring);
        el.style.transform = `translate3d(${spring.x.toFixed(2)}px, 0, 0)`;
        started = true;
      }
      if (started) kickFlipLoop();
    });
  });

  // Maximise/restore transitions: neighbours slide off left/right and target grows via clip-path without scaling text.
  $effect(() => {
    const target = maxKey;
    const current = untrack(() => renderedMaxKey);
    if (target === current) return;

    cancelMaxAnimations();
    const token = maxAnimToken;
    const reduced = prefersReducedMotion() || !stageEl;

    if (target !== null) {
      // Maximising
      const stageRect = stageEl?.getBoundingClientRect() ?? null;
      const targetEl = cardEls.get(target) ?? null;
      const targetRect = targetEl?.getBoundingClientRect() ?? null;
      if (stageEl) {
        preMaxScrollLeft = stageEl.scrollLeft;
        stopScrollSpring();
      }
      if (reduced || !stageRect || !targetEl || !targetRect) {
        renderedMaxKey = target;
        return;
      }
      const targetIdx = renderedItems.findIndex((entry) => entry.key === target);
      const anims: Animation[] = [];
      for (let i = 0; i < renderedItems.length; i++) {
        if (i === targetIdx) continue;
        const el = cardEls.get(renderedItems[i].key);
        if (!el || typeof el.animate !== "function") continue;
        const r = el.getBoundingClientRect();
        if (r.right < stageRect.left || r.left > stageRect.right) continue;
        const dir = i < targetIdx ? -1 : 1;
        const dist =
          dir < 0
            ? Math.max(120, targetRect.left - stageRect.left + 24)
            : Math.max(120, stageRect.right - targetRect.right + 24);
        anims.push(
          el.animate(
            [
              { transform: "translate3d(0, 0, 0)", opacity: 1 },
              {
                transform: `translate3d(${(dir * dist).toFixed(1)}px, 0, 0)`,
                opacity: 0,
              },
            ],
            {
              duration: 180,
              easing: "cubic-bezier(0.2, 0, 0, 1)",
              fill: "forwards",
            },
          ),
        );
      }
      maxAnimations = anims;
      const applyMax = () => {
        if (maxAnimToken !== token) return;
        for (const a of anims) {
          try {
            a.cancel();
          } catch {}
        }
        maxAnimations = [];
        flushSync(() => {
          renderedMaxKey = target;
        });
        const grownEl = cardEls.get(target);
        if (grownEl && typeof grownEl.animate === "function") {
          const nextRect = grownEl.getBoundingClientRect();
          const leftInset = Math.max(0, targetRect.left - nextRect.left);
          const rightInset = Math.max(0, nextRect.right - targetRect.right);
          if (leftInset > 1 || rightInset > 1) {
            const grow = grownEl.animate(
              [
                {
                  clipPath: `inset(0 ${rightInset.toFixed(1)}px 0 ${leftInset.toFixed(1)}px round 8px)`,
                },
                { clipPath: "inset(0 0 0 0 round 8px)" },
              ],
              { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" },
            );
            maxAnimations = [grow];
            void grow.finished
              .catch(() => {})
              .then(() => {
                if (maxAnimToken === token) maxAnimations = [];
              });
          }
        }
      };
      if (anims.length === 0) {
        applyMax();
      } else {
        void Promise.all(anims.map((a) => a.finished.catch(() => {}))).then(
          applyMax,
        );
      }
      return;
    }

    // Restoring from maximise back to exact scrollLeft and position.
    const savedScroll = preMaxScrollLeft;
    preMaxScrollLeft = null;
    flushSync(() => {
      renderedMaxKey = null;
    });
    if (stageEl && savedScroll !== null) {
      stageEl.scrollLeft = savedScroll;
      stageScrollLeft = savedScroll;
      scrollSpring = { x: savedScroll, v: 0 };
      scrollSpringTarget = savedScroll;
    }
    if (reduced || !stageEl) return;
    const stageRect = stageEl.getBoundingClientRect();
    const targetIdx =
      current !== null
        ? renderedItems.findIndex((entry) => entry.key === current)
        : -1;
    const anims: Animation[] = [];
    for (let i = 0; i < renderedItems.length; i++) {
      if (i === targetIdx) continue;
      const el = cardEls.get(renderedItems[i].key);
      if (!el || typeof el.animate !== "function") continue;
      const r = el.getBoundingClientRect();
      if (r.right < stageRect.left || r.left > stageRect.right) continue;
      const dir = targetIdx !== -1 && i < targetIdx ? -1 : 1;
      const dist = Math.min(360, Math.max(120, stageRect.width * 0.35));
      anims.push(
        el.animate(
          [
            {
              transform: `translate3d(${(dir * dist).toFixed(1)}px, 0, 0)`,
              opacity: 0,
            },
            { transform: "translate3d(0, 0, 0)", opacity: 1 },
          ],
          { duration: 220, easing: "cubic-bezier(0.2, 0, 0, 1)" },
        ),
      );
    }
    maxAnimations = anims;
    if (anims.length > 0) {
      void Promise.all(anims.map((a) => a.finished.catch(() => {}))).then(
        () => {
          if (maxAnimToken === token) maxAnimations = [];
        },
      );
    }
  });

  export function centerPane(id: Id, instant = false): void {
    const key = toKey(id);
    lastScrolledActiveKey = key;
    scrollCardIntoView(key, instant);
  }

  export function focusItem(id: Id): void {
    centerPane(id, false);
  }

  export function focusItemInstant(id: Id): void {
    centerPane(id, true);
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

  export function reloadWidthPrefs(): void {
    loadWidthPrefs(storageKey);
  }

  export function getCardRect(id: Id): DOMRect | null {
    const el = cardEls.get(toKey(id));
    if (!el) return null;
    return el.getBoundingClientRect();
  }

  export function getCardEl(id: Id): HTMLElement | null {
    return cardEls.get(toKey(id)) ?? null;
  }

  export function getStageRect(): DOMRect | null {
    return stageEl ? stageEl.getBoundingClientRect() : null;
  }

  let flightSavedScrollLeft: number | null = null;

  export function setFlightMode(active: boolean): void {
    if (!stageEl) return;
    if (active) {
      if (flightSavedScrollLeft === null) {
        flightSavedScrollLeft = stageEl.scrollLeft;
      }
      const saved = flightSavedScrollLeft;
      stageEl.style.overflow = "visible";
      stageEl.style.background = "transparent";
      if (rowEl) {
        rowEl.style.transform =
          saved > 0 ? `translate3d(-${saved.toFixed(2)}px, 0, 0)` : "";
      }
    } else {
      const saved = flightSavedScrollLeft;
      flightSavedScrollLeft = null;
      if (rowEl) rowEl.style.transform = "";
      stageEl.style.overflow = "";
      stageEl.style.background = "";
      if (saved !== null) {
        stageEl.scrollLeft = saved;
        stageScrollLeft = saved;
      }
    }
  }

  export function clearAllFlightStyles(): void {
    const saved = flightSavedScrollLeft;
    flightSavedScrollLeft = null;
    if (rowEl) {
      rowEl.style.transform = "";
    }
    if (stageEl) {
      stageEl.style.overflow = "";
      stageEl.style.background = "";
      if (saved !== null) {
        stageEl.scrollLeft = saved;
        stageScrollLeft = saved;
      }
    }
    for (const el of cardEls.values()) {
      el.style.transform = "";
      el.style.transformOrigin = "";
      el.style.clipPath = "";
      el.style.opacity = "";
      el.style.zIndex = "";
      el.style.willChange = "";
      el.style.transition = "";
    }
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

  function stopDragLoopTask(): void {
    if (stopDragLoop) {
      stopDragLoop();
      stopDragLoop = null;
    }
  }

  function clearDragPointerListeners(): void {
    if (dragWindowCleanup) {
      dragWindowCleanup();
      dragWindowCleanup = null;
    }
  }

  function clearDragEscapeListener(): void {
    if (dragEscapeCleanup) {
      dragEscapeCleanup();
      dragEscapeCleanup = null;
    }
  }

  function clearAllDragListeners(): void {
    stopDragLoopTask();
    clearDragPointerListeners();
    clearDragEscapeListener();
  }

  function applyProxyVisual(drag: ActiveDrag): void {
    if (proxyEl) {
      const x = drag.phase === "settling" ? drag.proxyXSpring.x : drag.proxyX;
      const y = drag.phase === "settling" ? drag.proxyYSpring.x : drag.proxyY;
      proxyEl.style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) scale(${drag.scaleSpring.x.toFixed(4)})`;
    }
    if (proxyShadowEl) {
      const o = Math.max(0, Math.min(1, drag.shadowSpring.x));
      proxyShadowEl.style.opacity = o.toFixed(3);
    }
  }

  function computeTargetDocLefts(drag: ActiveDrag): void {
    let cursor = drag.rowStartDocLeft;
    drag.targetDocLefts.clear();
    for (const key of drag.virtualOrder) {
      const snap = drag.snaps.get(key);
      if (!snap) continue;
      drag.targetDocLefts.set(key, cursor);
      cursor += snap.width + drag.gapPx;
    }
  }

  function updateVirtualOrder(drag: ActiveDrag): boolean {
    const dragSnap = drag.snaps.get(drag.key);
    if (!dragSnap) return false;
    const proxyCenterX = drag.proxyX + dragSnap.width / 2;
    let moved = false;

    // Step left only while crossing left neighbor center minus hysteresis slack.
    let curIdx = drag.virtualOrder.indexOf(drag.key);
    while (curIdx > 0) {
      const leftKey = drag.virtualOrder[curIdx - 1];
      const leftSnap = drag.snaps.get(leftKey);
      const leftDocLeft = drag.targetDocLefts.get(leftKey);
      if (!leftSnap || leftDocLeft === undefined) break;
      const leftCenterX = leftDocLeft - drag.currentScrollLeft + leftSnap.width / 2;
      if (proxyCenterX < leftCenterX - DRAG_HYSTERESIS_PX) {
        drag.virtualOrder[curIdx - 1] = drag.key;
        drag.virtualOrder[curIdx] = leftKey;
        computeTargetDocLefts(drag);
        curIdx -= 1;
        moved = true;
      } else {
        break;
      }
    }

    if (!moved) {
      while (curIdx >= 0 && curIdx < drag.virtualOrder.length - 1) {
        const rightKey = drag.virtualOrder[curIdx + 1];
        const rightSnap = drag.snaps.get(rightKey);
        const rightDocLeft = drag.targetDocLefts.get(rightKey);
        if (!rightSnap || rightDocLeft === undefined) break;
        const rightCenterX =
          rightDocLeft - drag.currentScrollLeft + rightSnap.width / 2;
        if (proxyCenterX > rightCenterX + DRAG_HYSTERESIS_PX) {
          drag.virtualOrder[curIdx + 1] = drag.key;
          drag.virtualOrder[curIdx] = rightKey;
          computeTargetDocLefts(drag);
          curIdx += 1;
          moved = true;
        } else {
          break;
        }
      }
    }

    if (moved && drag.reduced) {
      for (const [key, snap] of drag.snaps) {
        if (key === drag.key) continue;
        const dx = (drag.targetDocLefts.get(key) ?? snap.docLeft) - snap.docLeft;
        snap.el.style.transform =
          Math.abs(dx) < 0.25 ? "" : `translate3d(${dx.toFixed(2)}px, 0, 0)`;
      }
    }

    return moved;
  }

  function cancelSettleAnimations(drag: ActiveDrag): void {
    drag.settleToken += 1;
    for (const anim of drag.settleAnimations) {
      try {
        anim.cancel();
      } catch {
        // Ignore already-finished animations.
      }
    }
    drag.settleAnimations = [];
  }

  function flushSettleImmediately(cancelled: boolean): void {
    const drag = activeDrag;
    clearAllDragListeners();
    if (!drag) return;
    cancelSettleAnimations(drag);
    activeDrag = null;

    const finalIds = drag.virtualOrder
      .map((k) => drag.snaps.get(k)?.id)
      .filter((id): id is Id => id !== undefined);
    const changed =
      !cancelled &&
      finalIds.length === drag.originalOrder.length &&
      finalIds.some((id, idx) => id !== drag.originalOrder[idx]);

    // Apply the real DOM order once, synchronously, right before clearing transforms.
    if (changed) {
      flushSync(() => {
        onReorder?.(finalIds);
      });
    }

    for (const snap of drag.snaps.values()) {
      snap.el.style.transform = "";
      snap.el.classList.remove("slot-gap");
    }
    for (const el of cardEls.values()) {
      el.style.transform = "";
      el.classList.remove("slot-gap");
    }
    if (proxyEl) {
      proxyEl.style.pointerEvents = "none";
      proxyEl.style.transform = "";
    }
    if (proxyShadowEl) {
      proxyShadowEl.style.opacity = "0";
    }
    dragActive = false;
    dragKey = null;
    proxyView = null;
  }

  function ensureDragLoop(): void {
    if (stopDragLoop) return;
    stopDragLoop = scheduleSpringTask((dt) => {
      const drag = activeDrag;
      if (!drag) {
        stopDragLoop = null;
        return false;
      }

      let keepRunning = false;

      if (drag.phase === "dragging" && stageEl && drag.maxScrollLeft > 0) {
        let delta = 0;
        if (drag.pointerClientX < drag.stageLeft + AUTO_SCROLL_EDGE_PX) {
          const ratio = Math.min(
            1,
            (drag.stageLeft + AUTO_SCROLL_EDGE_PX - drag.pointerClientX) /
              AUTO_SCROLL_EDGE_PX,
          );
          delta = -Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        } else if (drag.pointerClientX > drag.stageRight - AUTO_SCROLL_EDGE_PX) {
          const ratio = Math.min(
            1,
            (drag.pointerClientX - (drag.stageRight - AUTO_SCROLL_EDGE_PX)) /
              AUTO_SCROLL_EDGE_PX,
          );
          delta = Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        }
        if (delta !== 0) {
          const nextScroll = Math.max(
            0,
            Math.min(drag.maxScrollLeft, drag.currentScrollLeft + delta),
          );
          if (nextScroll !== drag.currentScrollLeft) {
            drag.currentScrollLeft = nextScroll;
            stageEl.scrollLeft = nextScroll;
            updateVirtualOrder(drag);
          }
        }
        keepRunning = true;
      }

      if (drag.phase === "dragging") {
        if (!drag.reduced) {
          stepSpring(
            drag.scaleSpring,
            1.03,
            SPRING_LIFT.response,
            SPRING_LIFT.bounce,
            dt,
          );
          stepSpring(
            drag.shadowSpring,
            1,
            SPRING_LIFT.response,
            SPRING_LIFT.bounce,
            dt,
          );
          if (
            !isSpringSettled(drag.scaleSpring, 1.03, 0.0005, 0.002) ||
            !isSpringSettled(drag.shadowSpring, 1, 0.005, 0.01)
          ) {
            keepRunning = true;
          } else {
            snapSpring(drag.scaleSpring, 1.03);
            snapSpring(drag.shadowSpring, 1);
          }
        }
        keepRunning = true;
      }

      if (!drag.reduced) {
        for (const [key, snap] of drag.snaps) {
          if (key === drag.key) continue;
          const spring = drag.neighborSprings.get(key);
          if (!spring) continue;
          const targetDx =
            (drag.targetDocLefts.get(key) ?? snap.docLeft) - snap.docLeft;
          if (isSpringSettled(spring, targetDx)) {
            if (spring.x !== targetDx || spring.v !== 0) {
              snapSpring(spring, targetDx);
              snap.el.style.transform =
                Math.abs(targetDx) < 0.25
                  ? ""
                  : `translate3d(${targetDx.toFixed(2)}px, 0, 0)`;
            }
          } else {
            stepSpring(
              spring,
              targetDx,
              SPRING_NEIGHBOUR.response,
              SPRING_NEIGHBOUR.bounce,
              dt,
            );
            snap.el.style.transform = `translate3d(${spring.x.toFixed(2)}px, 0, 0)`;
            keepRunning = true;
          }
        }
      }

      applyProxyVisual(drag);

      if (!keepRunning) {
        stopDragLoop = null;
      }
      return keepRunning;
    });
  }

  function beginSettle(cancelled: boolean): void {
    const drag = activeDrag;
    clearDragPointerListeners();
    stopDragLoopTask();
    if (!drag || drag.phase === "settling") return;

    drag.cancelled = cancelled;
    if (cancelled) {
      drag.virtualOrder = [...drag.originalKeys];
      computeTargetDocLefts(drag);
    }

    if (drag.reduced || !proxyEl || typeof proxyEl.animate !== "function") {
      flushSettleImmediately(cancelled);
      return;
    }

    // Drop settle runs via element.animate() with precomputed spring keyframes (no JS frame loop).
    const durationMs = 320;
    const token = drag.settleToken + 1;
    drag.settleToken = token;
    drag.settleAnimations = [];
    drag.phase = "settling";
    dragActive = false;
    proxyEl.style.pointerEvents = "auto";

    const dragSnap = drag.snaps.get(drag.key);
    const targetDocLeft =
      drag.targetDocLefts.get(drag.key) ?? dragSnap?.docLeft ?? 0;
    const targetX = targetDocLeft - drag.currentScrollLeft;
    const targetY = dragSnap?.top ?? drag.proxyY;

    const anims: Animation[] = [
      proxyEl.animate(
        buildTranslateSpringKeyframes(drag.proxyX, drag.proxyY, targetX, targetY, {
          fromScale: drag.scaleSpring.x,
          toScale: 1,
          durationMs,
          response: SPRING_DROP.response,
          bounce: SPRING_DROP.bounce,
        }),
        { duration: durationMs, easing: "linear", fill: "forwards" },
      ),
    ];

    if (proxyShadowEl && typeof proxyShadowEl.animate === "function") {
      const fromShadow = Math.max(0, Math.min(1, drag.shadowSpring.x));
      anims.push(
        proxyShadowEl.animate(
          [{ opacity: fromShadow }, { opacity: 0 }],
          { duration: durationMs, easing: "cubic-bezier(0.2, 0, 0, 1)", fill: "forwards" },
        ),
      );
    }

    for (const [key, snap] of drag.snaps) {
      if (key === drag.key) continue;
      const spring = drag.neighborSprings.get(key);
      const fromDx = spring?.x ?? 0;
      const targetDx =
        (drag.targetDocLefts.get(key) ?? snap.docLeft) - snap.docLeft;
      if (Math.abs(targetDx - fromDx) < 0.25) {
        if (spring) snapSpring(spring, targetDx);
        snap.el.style.transform =
          Math.abs(targetDx) < 0.25
            ? ""
            : `translate3d(${targetDx.toFixed(2)}px, 0, 0)`;
        continue;
      }
      if (typeof snap.el.animate === "function") {
        anims.push(
          snap.el.animate(
            buildTranslateSpringKeyframes(fromDx, 0, targetDx, 0, {
              fromScale: 1,
              toScale: 1,
              durationMs,
              response: SPRING_NEIGHBOUR.response,
              bounce: SPRING_NEIGHBOUR.bounce,
            }),
            { duration: durationMs, easing: "linear", fill: "forwards" },
          ),
        );
      } else {
        snap.el.style.transform =
          Math.abs(targetDx) < 0.25
            ? ""
            : `translate3d(${targetDx.toFixed(2)}px, 0, 0)`;
      }
    }

    drag.settleAnimations = anims;
    void Promise.all(anims.map((a) => a.finished.catch(() => {}))).then(() => {
      if (activeDrag !== drag || drag.settleToken !== token) return;
      flushSettleImmediately(drag.cancelled);
    });
  }

  function attachDragWindowListeners(drag: ActiveDrag): void {
    clearDragPointerListeners();
    const onWindowMove = (moveEvent: PointerEvent) => {
      if (!activeDrag || activeDrag.phase !== "dragging") return;
      if (moveEvent.pointerId !== activeDrag.pointerId) return;
      moveEvent.preventDefault();
      // Zero Svelte $state writes or layout reads inside pointermove.
      activeDrag.pointerClientX = moveEvent.clientX;
      activeDrag.pointerClientY = moveEvent.clientY;
      activeDrag.proxyX = moveEvent.clientX - activeDrag.grabOffsetX;
      activeDrag.proxyY = moveEvent.clientY - activeDrag.grabOffsetY;
      activeDrag.velocity.push(
        moveEvent.clientX,
        moveEvent.clientY,
        performance.now(),
      );
      applyProxyVisual(activeDrag);
      if (updateVirtualOrder(activeDrag) && !activeDrag.reduced) {
        ensureDragLoop();
      }
    };
    const onWindowUp = (upEvent: PointerEvent) => {
      if (!activeDrag || activeDrag.phase !== "dragging") return;
      if (upEvent.pointerId !== activeDrag.pointerId) return;
      beginSettle(false);
    };
    const onWindowCancel = (cancelEvent: PointerEvent) => {
      if (!activeDrag || activeDrag.phase !== "dragging") return;
      if (cancelEvent.pointerId !== activeDrag.pointerId) return;
      beginSettle(true);
    };
    const onWindowBlur = () => {
      if (!activeDrag || activeDrag.phase !== "dragging") return;
      beginSettle(false);
    };

    window.addEventListener("pointermove", onWindowMove, { passive: false });
    window.addEventListener("pointerup", onWindowUp);
    window.addEventListener("pointercancel", onWindowCancel);
    window.addEventListener("blur", onWindowBlur);

    dragWindowCleanup = () => {
      window.removeEventListener("pointermove", onWindowMove);
      window.removeEventListener("pointerup", onWindowUp);
      window.removeEventListener("pointercancel", onWindowCancel);
      window.removeEventListener("blur", onWindowBlur);
    };

    if (!dragEscapeCleanup) {
      const onWindowKeydown = (keyEvent: KeyboardEvent) => {
        if (keyEvent.key === "Escape" && activeDrag) {
          keyEvent.preventDefault();
          keyEvent.stopPropagation();
          if (activeDrag.phase === "settling") {
            flushSettleImmediately(true);
          } else {
            beginSettle(true);
          }
        }
      };
      window.addEventListener("keydown", onWindowKeydown, true);
      dragEscapeCleanup = () => {
        window.removeEventListener("keydown", onWindowKeydown, true);
      };
    }

    if (drag.phase === "dragging") {
      drag.velocity.reset(drag.pointerClientX, drag.pointerClientY);
    }
  }

  function handleProxyPointerDown(event: PointerEvent): void {
    const drag = activeDrag;
    if (!drag || drag.phase !== "settling" || event.button !== 0 || !proxyEl) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();

    // Sample live animated transforms before canceling settle animations so re-grab has zero jump.
    const proxyRect = proxyEl.getBoundingClientRect();
    const dragSnap = drag.snaps.get(drag.key);
    const baseW = dragSnap?.width ?? proxyView?.width ?? proxyRect.width;
    const baseH = dragSnap?.height ?? proxyView?.height ?? proxyRect.height;
    const liveProxyX = proxyRect.left + proxyRect.width / 2 - baseW / 2;
    const liveProxyY = proxyRect.top + proxyRect.height / 2 - baseH / 2;
    const liveScale = baseW > 0 ? Math.max(1, proxyRect.width / baseW) : 1;
    const liveShadow = proxyShadowEl
      ? Number.parseFloat(getComputedStyle(proxyShadowEl).opacity) || 0
      : 0;
    const liveNeighbors = new Map<string, number>();
    for (const [key, snap] of drag.snaps) {
      if (key === drag.key) continue;
      const t = getComputedStyle(snap.el).transform;
      const m = t && t !== "none" ? new DOMMatrixReadOnly(t) : null;
      liveNeighbors.set(key, m ? m.m41 : 0);
    }

    cancelSettleAnimations(drag);

    for (const [key, dx] of liveNeighbors) {
      const spring = drag.neighborSprings.get(key);
      if (spring) {
        spring.x = dx;
        spring.v = 0;
      }
      const snap = drag.snaps.get(key);
      if (snap) {
        snap.el.style.transform =
          Math.abs(dx) < 0.25 ? "" : `translate3d(${dx.toFixed(2)}px, 0, 0)`;
      }
    }

    drag.proxyX = liveProxyX;
    drag.proxyY = liveProxyY;
    drag.proxyXSpring = { x: liveProxyX, v: 0 };
    drag.proxyYSpring = { x: liveProxyY, v: 0 };
    drag.scaleSpring = { x: liveScale, v: 0 };
    drag.shadowSpring = { x: liveShadow, v: 0 };
    drag.grabOffsetX = event.clientX - drag.proxyX;
    drag.grabOffsetY = event.clientY - drag.proxyY;
    drag.pointerClientX = event.clientX;
    drag.pointerClientY = event.clientY;
    drag.pointerId = event.pointerId;
    drag.cancelled = false;
    drag.phase = "dragging";
    dragActive = true;
    proxyEl.style.pointerEvents = "none";
    applyProxyVisual(drag);
    attachDragWindowListeners(drag);
    ensureDragLoop();
  }

  function startDragReorder(id: Id, key: string, event: PointerEvent): void {
    if (
      event.button !== 0 ||
      hasActiveMaximize ||
      isSingleFillActive ||
      items.length < 2 ||
      !stageEl ||
      !rowEl
    ) {
      return;
    }

    // Flush any prior settling card first so dragging another card never corrupts state.
    if (activeDrag) {
      flushSettleImmediately(false);
    }

    const dragCardEl = cardEls.get(key);
    if (!dragCardEl) return;
    event.preventDefault();
    event.stopPropagation();

    // Cancel any active minimise FLIP spring before taking the one-time snapshot.
    stopFlipLoop?.();
    stopFlipLoop = null;
    for (const [k, el] of cardEls) {
      if (flipSprings.has(k)) {
        el.style.transform = "";
      }
    }
    flipSprings.clear();

    const stageRect = stageEl.getBoundingClientRect();
    const startScrollLeft = stageEl.scrollLeft;
    const maxScrollLeft = Math.max(0, stageEl.scrollWidth - stageEl.clientWidth);

    const snaps = new Map<string, CardSnap>();
    const orderedKeys: string[] = [];
    const orderedIds: Id[] = [];
    const neighborSprings = new Map<string, Spring>();

    for (const item of items) {
      const itemId = getId(item);
      const itemKey = toKey(itemId);
      const el = cardEls.get(itemKey);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      snaps.set(itemKey, {
        id: itemId,
        key: itemKey,
        el,
        docLeft: rect.left + startScrollLeft,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      });
      orderedKeys.push(itemKey);
      orderedIds.push(itemId);
      if (itemKey !== key) {
        neighborSprings.set(itemKey, { x: 0, v: 0 });
      }
    }

    const dragSnap = snaps.get(key);
    if (!dragSnap || orderedKeys.length < 2) return;

    const firstSnap = snaps.get(orderedKeys[0])!;
    const secondSnap = snaps.get(orderedKeys[1]);
    const gapPx = secondSnap
      ? Math.max(0, secondSnap.docLeft - (firstSnap.docLeft + firstSnap.width))
      : 8;

    const draggedItem = items.find((it) => toKey(getId(it)) === key);
    const info: DragProxyInfo =
      draggedItem && getDragProxyInfo
        ? getDragProxyInfo(draggedItem)
        : {
            title:
              (draggedItem && getMinimizedLabel?.(draggedItem)) ?? "Card",
            subtitle: "",
            lines: [],
            accent: draggedItem ? getAccent?.(draggedItem) ?? null : null,
          };

    onFocusItem?.(id);
    const reduced = prefersReducedMotion();

    const drag: ActiveDrag = {
      phase: "dragging",
      cancelled: false,
      id,
      key,
      pointerId: event.pointerId,
      originalOrder: orderedIds,
      originalKeys: [...orderedKeys],
      virtualOrder: [...orderedKeys],
      snaps,
      targetDocLefts: new Map(),
      neighborSprings,
      gapPx,
      rowStartDocLeft: firstSnap.docLeft,
      stageLeft: stageRect.left,
      stageRight: stageRect.right,
      maxScrollLeft,
      currentScrollLeft: startScrollLeft,
      grabOffsetX: event.clientX - (dragSnap.docLeft - startScrollLeft),
      grabOffsetY: event.clientY - dragSnap.top,
      pointerClientX: event.clientX,
      pointerClientY: event.clientY,
      proxyX: dragSnap.docLeft - startScrollLeft,
      proxyY: dragSnap.top,
      proxyXSpring: { x: dragSnap.docLeft - startScrollLeft, v: 0 },
      proxyYSpring: { x: dragSnap.top, v: 0 },
      scaleSpring: { x: 1, v: 0 },
      shadowSpring: { x: 0, v: 0 },
      velocity: new VelocityTracker(),
      reduced,
      settleAnimations: [],
      settleToken: 0,
    };
    computeTargetDocLefts(drag);
    activeDrag = drag;

    flushSync(() => {
      dragActive = true;
      dragKey = key;
      proxyView = {
        title: info.title,
        subtitle: info.subtitle ?? "",
        lines: info.lines ?? [],
        accent: info.accent ?? null,
        width: dragSnap.width,
        height: dragSnap.height,
      };
    });

    applyProxyVisual(drag);
    attachDragWindowListeners(drag);
    ensureDragLoop();
  }

  function moveDragReorder(_event: PointerEvent): void {
    // Handled via window pointermove listener so DOM reorders never drop capture.
  }

  function endDragReorder(_event: PointerEvent): void {
    // Handled via window pointerup/pointercancel listeners.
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
    if (centerPadding && activeId !== null) {
      void tick().then(() => centerPane(activeId, false));
    }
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
    if (activeDrag) {
      const isInvalid =
        !liveKeys.has(activeDrag.key) ||
        minimizedKeySet.has(activeDrag.key) ||
        hasActiveMaximize ||
        items.length < 2 ||
        isSingleFillActive;
      if (isInvalid) {
        flushSettleImmediately(true);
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
    if (activeDrag !== null || resizeState !== null) return;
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

  let renderWindowRange = $derived.by(() => {
    if (hasActiveMaximize || isSingleFillActive) {
      return { start: 0, end: renderedItems.length - 1 };
    }
    const n = renderedItems.length;
    if (n === 0) return { start: 0, end: -1 };
    const leftEdge = stageScrollLeft;
    const rightEdge = stageScrollLeft + Math.max(320, stageClientWidth);
    let cursor = 8 + stripPads.start;
    let firstVis = -1;
    let lastVis = -1;
    for (let i = 0; i < n; i++) {
      const w = renderedItems[i].isMinimized ? 36 : renderedItems[i].width;
      const start = cursor;
      const end = cursor + w;
      if (end >= leftEdge && start <= rightEdge) {
        if (firstVis === -1) firstVis = i;
        lastVis = i;
      }
      cursor += w + 8;
    }
    if (firstVis === -1) {
      return { start: 0, end: Math.min(n - 1, 2) };
    }
    return {
      start: Math.max(0, firstVis - 1),
      end: Math.min(n - 1, lastVis + 1),
    };
  });

  onMount(() => {
    let lastClientW = 0;
    const updateMetrics = () => {
      if (!stageEl) return;
      const nextW = stageEl.clientWidth || 1200;
      const changed = lastClientW !== nextW;
      lastClientW = nextW;
      stageScrollLeft = stageEl.scrollLeft;
      stageClientWidth = nextW;
      if (
        changed &&
        centerPadding &&
        activeId !== null &&
        activeDrag === null &&
        resizeState === null &&
        !hasActiveMaximize
      ) {
        void tick().then(() => {
          if (activeId !== null && !hasActiveMaximize) {
            scrollCardIntoView(toKey(activeId), true);
          }
        });
      }
    };
    const onScroll = () => {
      if (!stageEl) return;
      stageScrollLeft = stageEl.scrollLeft;
    };
    const onUserIntent = () => {
      stopScrollSpring();
    };
    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(updateMetrics)
        : null;
    if (stageEl) {
      updateMetrics();
      stageEl.addEventListener("scroll", onScroll, { passive: true });
      stageEl.addEventListener("wheel", onUserIntent, { passive: true });
      stageEl.addEventListener("pointerdown", onUserIntent, { passive: true });
      stageEl.addEventListener("touchstart", onUserIntent, { passive: true });
      ro?.observe(stageEl);
    }
    return () => {
      stageEl?.removeEventListener("scroll", onScroll);
      stageEl?.removeEventListener("wheel", onUserIntent);
      stageEl?.removeEventListener("pointerdown", onUserIntent);
      stageEl?.removeEventListener("touchstart", onUserIntent);
      ro?.disconnect();
      stopScrollSpring();
      cancelMaxAnimations();
      if (activeDrag) cancelSettleAnimations(activeDrag);
      clearAllDragListeners();
      activeDrag = null;
      stopFlipLoop?.();
      stopFlipLoop = null;
      flipSprings.clear();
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
    dragActive && "is-dragging",
  ]}
  role="region"
  aria-label={ariaLabel}
  bind:this={stageEl}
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
      style:padding-left={stripPads.start > 0 ? `${stripPads.start}px` : undefined}
      style:padding-right={stripPads.end > 0 ? `${stripPads.end}px` : undefined}
      bind:this={rowEl}
    >
      {#each renderedItems as entry (entry.id)}
        <div
          class={[
            "card-slot",
            entry.isMinimized && !entry.isHiddenByMax && "slot-minimized",
            entry.isFullWidth && "slot-fill",
            entry.isHiddenByMax && "slot-hidden",
            dragKey === entry.key && "slot-gap",
          ]}
          style:width={entry.isFullWidth
            ? undefined
            : entry.isMinimized
              ? "36px"
              : `${entry.width}px`}
          style:min-width={entry.isFullWidth || entry.isMinimized
            ? undefined
            : `${resolvedMinWidth}px`}
          transition:paneTransition
          {@attach getCardElAttachment(entry.key)}
        >
          {#if entry.isMinimized && !entry.isHiddenByMax}
            <button
              type="button"
              class={["card-minimized", entry.accent !== null && "has-accent"]}
              style:--card-accent={entry.accent ?? undefined}
              aria-label={getMinimizedLabel?.(entry.item)}
              data-tooltip={getMinimizedLabel ? "" : undefined}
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
                entry.isDragging && "card-dragging",
              ]}
              data-active={entry.isActive ? "true" : "false"}
              style:--card-accent={entry.accent ?? undefined}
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
                isInRenderWindow:
                  entry.index >= renderWindowRange.start &&
                  entry.index <= renderWindowRange.end,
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
        </div>
      {/each}
    </div>
  {/if}
</div>

{#if proxyView}
  <div
    class={["drag-proxy", proxyView.accent && "has-accent"]}
    style:width={`${proxyView.width}px`}
    style:height={`${proxyView.height}px`}
    style:--card-accent={proxyView.accent ?? undefined}
    aria-hidden="true"
    bind:this={proxyEl}
    onpointerdown={handleProxyPointerDown}
  >
    <div class="drag-proxy-shadow" bind:this={proxyShadowEl}></div>
    <div class="drag-proxy-header">
      <span class="drag-proxy-title">{proxyView.title}</span>
      {#if proxyView.subtitle}
        <span class="drag-proxy-subtitle">{proxyView.subtitle}</span>
      {/if}
    </div>
    <div class="drag-proxy-body">
      {#if proxyView.lines.length > 0}
        {#each proxyView.lines as line}
          <p class="drag-proxy-line">{line}</p>
        {/each}
      {:else}
        <div class="drag-proxy-bar bar-long"></div>
        <div class="drag-proxy-bar bar-med"></div>
        <div class="drag-proxy-bar bar-short"></div>
      {/if}
    </div>
  </div>
{/if}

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
    position: relative;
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

  .card-slot {
    position: relative;
    height: 100%;
    flex-shrink: 0;
    display: flex;
    contain: layout paint style;
  }

  .card-slot.slot-gap {
    opacity: 0.35;
  }

  .drag-proxy {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 90;
    display: flex;
    flex-direction: column;
    border-radius: 8px;
    border: 1px solid var(--accent);
    background: var(--reader);
    color: var(--text);
    pointer-events: none;
    transform-origin: center center;
    will-change: transform;
    contain: layout style;
  }

  .drag-proxy.has-accent {
    border-top: 3px solid var(--card-accent);
  }

  .drag-proxy-shadow {
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: 8px;
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.28),
      0 4px 12px rgba(0, 0, 0, 0.14);
    opacity: 0;
    pointer-events: none;
    will-change: opacity;
  }

  .drag-proxy-header {
    height: 52px;
    padding: 0 12px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
    overflow: hidden;
  }

  .drag-proxy-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .drag-proxy-subtitle {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .drag-proxy-body {
    flex: 1;
    min-height: 0;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    overflow: hidden;
  }

  .drag-proxy-line {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .drag-proxy-bar {
    height: 10px;
    border-radius: 4px;
    background: var(--selected);
  }

  .drag-proxy-bar.bar-long {
    width: 82%;
  }

  .drag-proxy-bar.bar-med {
    width: 66%;
  }

  .drag-proxy-bar.bar-short {
    width: 48%;
  }

  .card-slot.slot-fill {
    flex: 1;
    width: auto;
    min-width: 0;
  }

  .card-slot.slot-hidden {
    display: none;
  }

  .card-minimized {
    appearance: none;
    width: 100%;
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
    transition: background-color var(--motion-duration, 200ms)
      var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
  }

  .card-minimized.has-accent {
    border-top: 3px solid var(--card-accent);
  }

  .card-minimized:hover {
    background: var(--list);
  }

  .tiled-card {
    position: relative;
    width: 100%;
    height: 100%;
    flex: 1;
    min-width: 0;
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
    border-color: var(--accent);
  }

  .tiled-card.card-fill {
    flex: 1;
    width: auto;
    min-width: 0;
    height: 100%;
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
    transition: background-color var(--motion-duration, 200ms)
      var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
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
    .card-slot,
    .card-minimized,
    .tiled-card,
    .resize-handle::after {
      transition: none;
    }
  }
</style>
