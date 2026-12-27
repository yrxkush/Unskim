import { subscribeMenuOpen } from "./contextMenus";

export type CombinedDrawerState =
  | "hidden"
  | "opening"
  | "open"
  | "closing"
  | "pinned";

export interface CombinedAutoHideOptions {
  openDelayMs?: number;
  closeDelayMs?: number;
  animMs?: number;
  edgePx?: number;
  exitMarginPx?: number;
  getDrawerWidth: () => number;
  isMenuOpen: () => boolean;
  onChange: (state: CombinedDrawerState, lastEvent: string) => void;
}

export interface CombinedAutoHideController {
  getState: () => CombinedDrawerState;
  getLastEvent: () => string;
  configure: (enabled: boolean, pinned: boolean) => void;
  toggle: () => void;
  hideNow: () => void;
  setKeyboardFocus: (focused: boolean) => void;
  clearKeyboardFocus: () => void;
  pointerDownOutside: () => void;
  destroy: () => void;
}

export function isCombinedDrawerShown(state: CombinedDrawerState): boolean {
  return state === "opening" || state === "open";
}

const DEFAULT_OPEN_DELAY_MS = 80;
const DEFAULT_CLOSE_DELAY_MS = 300;
const DEFAULT_ANIM_MS = 200;
const DEFAULT_EDGE_PX = 12;
const DEFAULT_EXIT_MARGIN_PX = 16;

/**
 * Independent auto-hide controller for the Combined single drawer.
 * Drives transitions from one `window` `pointermove` listener by pointer x coordinate.
 */
export function createCombinedAutoHide(
  opts: CombinedAutoHideOptions,
): CombinedAutoHideController {
  const openDelayMs = opts.openDelayMs ?? DEFAULT_OPEN_DELAY_MS;
  const closeDelayMs = opts.closeDelayMs ?? DEFAULT_CLOSE_DELAY_MS;
  const animMs = opts.animMs ?? DEFAULT_ANIM_MS;
  const edgePx = opts.edgePx ?? DEFAULT_EDGE_PX;
  const exitMarginPx = opts.exitMarginPx ?? DEFAULT_EXIT_MARGIN_PX;

  let enabled = false;
  let state: CombinedDrawerState = "hidden";
  let lastEvent = "init";
  let destroyed = false;
  let hasKeyboardFocus = false;
  let waitingForPostFocusMove = false;
  let lastPointerX: number | null = null;
  let listenersAttached = false;

  // Strictly one openTimer and one closeTimer; starting either cancels the other.
  let openTimer: ReturnType<typeof setTimeout> | null = null;
  let closeTimer: ReturnType<typeof setTimeout> | null = null;
  let settleTimer: ReturnType<typeof setTimeout> | null = null;

  function clearOpenTimer(): void {
    if (openTimer !== null) {
      clearTimeout(openTimer);
      openTimer = null;
    }
  }

  function clearCloseTimer(): void {
    if (closeTimer !== null) {
      clearTimeout(closeTimer);
      closeTimer = null;
    }
  }

  function clearSettleTimer(): void {
    if (settleTimer !== null) {
      clearTimeout(settleTimer);
      settleTimer = null;
    }
  }

  function clearAllTimers(): void {
    clearOpenTimer();
    clearCloseTimer();
    clearSettleTimer();
  }

  function emit(next: CombinedDrawerState, reason: string): void {
    if (destroyed) return;
    const changed = next !== state || reason !== lastEvent;
    state = next;
    lastEvent = reason;
    if (changed) {
      opts.onChange(state, lastEvent);
    }
  }

  function insideDrawerZone(x: number): boolean {
    return x <= opts.getDrawerWidth() + exitMarginPx;
  }

  function beginOpen(reason: string): void {
    if (destroyed || !enabled || state === "pinned") return;
    clearCloseTimer();
    clearOpenTimer();
    clearSettleTimer();
    if (state === "open") {
      emit("open", reason);
      return;
    }
    emit("opening", reason);
    settleTimer = setTimeout(() => {
      settleTimer = null;
      if (!destroyed && enabled && state === "opening") {
        emit("open", "open-settled");
      }
    }, animMs);
  }

  function beginClose(reason: string): void {
    if (destroyed || !enabled || state === "pinned" || state === "hidden") {
      clearAllTimers();
      return;
    }
    clearOpenTimer();
    clearCloseTimer();
    clearSettleTimer();
    if (state === "closing") {
      emit("closing", reason);
      return;
    }
    emit("closing", reason);
    settleTimer = setTimeout(() => {
      settleTimer = null;
      if (!destroyed && enabled && state === "closing") {
        emit("hidden", "close-settled");
      }
    }, animMs);
  }

  function scheduleOpen(reason: string): void {
    clearCloseTimer();
    if (openTimer !== null || state === "open" || state === "opening") return;
    lastEvent = reason;
    opts.onChange(state, lastEvent);
    openTimer = setTimeout(() => {
      openTimer = null;
      if (!destroyed && enabled && state === "hidden") {
        beginOpen("edge-dwell-open");
      }
    }, openDelayMs);
  }

  function scheduleClose(reason: string): void {
    clearOpenTimer();
    if (opts.isMenuOpen() || hasKeyboardFocus) {
      clearCloseTimer();
      return;
    }
    if (closeTimer !== null || state === "hidden" || state === "closing") return;
    lastEvent = reason;
    opts.onChange(state, lastEvent);
    closeTimer = setTimeout(() => {
      closeTimer = null;
      if (!destroyed && enabled && !opts.isMenuOpen() && !hasKeyboardFocus) {
        beginClose("outside-delay-close");
      }
    }, closeDelayMs);
  }

  function evaluatePointerX(x: number, source: string): void {
    if (destroyed || !enabled || state === "pinned") return;
    lastPointerX = x;
    if (opts.isMenuOpen()) {
      clearCloseTimer();
      emit(state, "menu-hold");
      return;
    }
    waitingForPostFocusMove = false;

    if (state === "hidden") {
      if (x <= edgePx) {
        scheduleOpen(`${source}:edge(${Math.round(x)})`);
      } else if (openTimer !== null) {
        clearOpenTimer();
        emit("hidden", `${source}:edge-cancel(${Math.round(x)})`);
      }
      return;
    }

    if (state === "closing") {
      if (insideDrawerZone(x)) {
        beginOpen(`${source}:reverse-in(${Math.round(x)})`);
      }
      return;
    }

    // state === "opening" || state === "open"
    if (insideDrawerZone(x)) {
      clearCloseTimer();
      if (closeTimer === null) {
        emit(state, `${source}:stay(${Math.round(x)})`);
      }
    } else if (!hasKeyboardFocus) {
      scheduleClose(`${source}:outside(${Math.round(x)})`);
    }
  }

  const onWindowPointerMove = (event: PointerEvent): void => {
    if (!enabled || state === "pinned") return;
    evaluatePointerX(event.clientX, "move");
  };

  const onDocumentPointerLeave = (event: PointerEvent | MouseEvent): void => {
    if (!enabled || state === "pinned") return;
    if (opts.isMenuOpen()) return;
    if (state === "hidden" && event.clientX <= edgePx) {
      beginOpen(`left-exit(${Math.round(event.clientX)})`);
    } else if (
      (state === "open" || state === "opening") &&
      !hasKeyboardFocus &&
      event.clientX > edgePx
    ) {
      lastPointerX = null;
      scheduleClose("window-leave");
    }
  };

  const onWindowBlur = (): void => {
    if (!enabled || state === "pinned") return;
    clearAllTimers();
    hasKeyboardFocus = false;
    lastPointerX = null;
    waitingForPostFocusMove = false;
    if (state !== "hidden") {
      beginClose("window-blur");
    } else {
      emit("hidden", "window-blur");
    }
  };

  const onWindowFocus = (): void => {
    if (!enabled || state === "pinned") return;
    if (state === "hidden") {
      waitingForPostFocusMove = true;
      lastPointerX = null;
      emit("hidden", "window-focus-wait");
    }
  };

  const onVisibilityChange = (): void => {
    if (document.hidden) onWindowBlur();
  };

  function syncListeners(): void {
    if (typeof window === "undefined") return;
    const shouldAttach = !destroyed && enabled;
    if (shouldAttach && !listenersAttached) {
      listenersAttached = true;
      window.addEventListener("pointermove", onWindowPointerMove, {
        passive: true,
      });
      document.addEventListener("mouseleave", onDocumentPointerLeave);
      window.addEventListener("blur", onWindowBlur);
      window.addEventListener("focus", onWindowFocus);
      document.addEventListener("visibilitychange", onVisibilityChange);
    } else if (!shouldAttach && listenersAttached) {
      listenersAttached = false;
      window.removeEventListener("pointermove", onWindowPointerMove);
      document.removeEventListener("mouseleave", onDocumentPointerLeave);
      window.removeEventListener("blur", onWindowBlur);
      window.removeEventListener("focus", onWindowFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    }
  }

  const unsubscribeMenu = subscribeMenuOpen((open) => {
    if (destroyed || !enabled || state === "pinned") return;
    if (open) {
      clearCloseTimer();
      clearOpenTimer();
      emit(state, "menu-open");
      return;
    }
    // Native menu closed: recalculate from last known pointer position.
    if (state === "opening" || state === "open") {
      if (hasKeyboardFocus) {
        emit(state, "menu-close-focus");
      } else if (lastPointerX !== null && insideDrawerZone(lastPointerX)) {
        clearCloseTimer();
        emit(state, `menu-close-in(${Math.round(lastPointerX)})`);
      } else {
        scheduleClose("menu-close-out");
      }
    }
  });

  return {
    getState: () => state,
    getLastEvent: () => lastEvent,

    configure(nextEnabled: boolean, nextPinned: boolean): void {
      if (destroyed) return;
      const wasEnabled = enabled;
      enabled = nextEnabled;
      syncListeners();

      if (!enabled) {
        clearAllTimers();
        hasKeyboardFocus = false;
        lastPointerX = null;
        waitingForPostFocusMove = false;
        emit("hidden", "disabled");
        return;
      }
      if (nextPinned) {
        clearAllTimers();
        hasKeyboardFocus = false;
        waitingForPostFocusMove = false;
        emit("pinned", "pinned");
        return;
      }
      if (state === "pinned") {
        clearAllTimers();
        hasKeyboardFocus = false;
        beginClose("unpinned");
      } else if (!wasEnabled) {
        clearAllTimers();
        emit("hidden", "enabled");
      }
    },

    toggle(): void {
      if (destroyed || !enabled || state === "pinned") return;
      if (state === "opening" || state === "open") {
        hasKeyboardFocus = false;
        beginClose("toggle-close");
      } else {
        beginOpen("toggle-open");
      }
    },

    hideNow(): void {
      if (destroyed || !enabled || state === "pinned") return;
      hasKeyboardFocus = false;
      if (opts.isMenuOpen()) {
        clearCloseTimer();
        return;
      }
      beginClose("hide-now");
    },

    setKeyboardFocus(focused: boolean): void {
      if (destroyed || !enabled || state === "pinned") return;
      hasKeyboardFocus = focused;
      if (focused) {
        clearCloseTimer();
        if (state === "hidden" || state === "closing") {
          beginOpen("focus-visible");
        } else {
          emit(state, "focus-visible");
        }
      } else if (
        (state === "open" || state === "opening") &&
        (lastPointerX === null || !insideDrawerZone(lastPointerX))
      ) {
        scheduleClose("focus-left");
      }
    },

    clearKeyboardFocus(): void {
      hasKeyboardFocus = false;
      if (destroyed || !enabled || state === "pinned") return;
      if (waitingForPostFocusMove) return;
      if (
        (state === "open" || state === "opening") &&
        lastPointerX !== null &&
        !insideDrawerZone(lastPointerX)
      ) {
        scheduleClose("focus-cleared");
      }
    },

    pointerDownOutside(): void {
      if (destroyed || !enabled || state === "pinned") return;
      hasKeyboardFocus = false;
      if (state === "opening" || state === "open") {
        beginClose("pointer-outside");
      }
    },

    destroy(): void {
      if (destroyed) return;
      destroyed = true;
      enabled = false;
      clearAllTimers();
      syncListeners();
      unsubscribeMenu();
    },
  };
}
