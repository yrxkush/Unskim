import { subscribeMenuOpen } from "./contextMenus";

export type DrawerState = "hidden" | "opening" | "open" | "closing" | "pinned";

type HoldReason = "edge" | "drawer" | "focus" | "manual" | "menu";

export interface AutoHideSidebarSyncState {
  enabled: boolean;
  pinned: boolean;
  suspended: boolean;
}

export interface AutoHideSidebarOptions {
  delayMs?: number;
  openAnimMs?: number;
  closeAnimMs?: number;
  edgeWidthPx?: number;
  isMenuOpen: () => boolean;
  isSuspended?: () => boolean;
  getDrawerEl?: () => HTMLElement | null;
  onStateChange: (state: DrawerState) => void;
}

export interface AutoHideSidebarController {
  getState: () => DrawerState;
  sync: (next: AutoHideSidebarSyncState) => void;
  toggle: () => void;
  forceOpen: () => void;
  reconcile: () => void;
  hideNow: (immediate?: boolean) => void;
  reset: () => void;
  enterEdge: () => void;
  leaveEdge: () => void;
  enterDrawer: () => void;
  leaveDrawer: () => void;
  setKeyboardFocus: (focused: boolean) => void;
  clearKeyboardFocus: () => void;
  pointerDownOutside: () => void;
  pointerLeaveWindow: () => void;
  windowBlur: () => void;
  destroy: () => void;
}

const DEFAULT_HIDE_DELAY_MS = 300;
const DEFAULT_OPEN_ANIM_MS = 200;
const DEFAULT_CLOSE_ANIM_MS = 200;
const DEFAULT_EDGE_WIDTH_PX = 16;
const EDGE_WAKE_DWELL_MS = 20;

export function isDrawerOverlayShown(state: DrawerState): boolean {
  return state === "opening" || state === "open";
}

/**
 * Single deterministic state controller for the auto-hide sidebar/drawer overlay.
 *
 * Invariants:
 * - `!enabled` -> always `"hidden"`, no holds, no timers, no window pointer listeners.
 * - `enabled && pinned` -> always `"pinned"`, no holds, no timers, no window pointer listeners.
 * - `enabled && !pinned && suspended` -> transient holds are cleared and state resets to `"hidden"`
 *   so closing Settings / Compare / Task View / Focus Mode always starts fresh.
 * - `forceOpen()` / `toggle()` bypasses hover, menu, and suspension holds so explicit user action
 *   always wins immediately.
 */
export function createAutoHideSidebar(
  opts: AutoHideSidebarOptions,
): AutoHideSidebarController {
  const delayMs = opts.delayMs ?? DEFAULT_HIDE_DELAY_MS;
  const openAnimMs = opts.openAnimMs ?? DEFAULT_OPEN_ANIM_MS;
  const closeAnimMs = opts.closeAnimMs ?? DEFAULT_CLOSE_ANIM_MS;
  const edgeWidthPx = opts.edgeWidthPx ?? DEFAULT_EDGE_WIDTH_PX;

  let enabled = false;
  let pinned = false;
  let suspendedFlag = false;
  let state: DrawerState = "hidden";
  let destroyed = false;
  let trackingPointer = false;
  let lastPointer: { x: number; y: number } | null = null;
  let pointerEnteredDrawer = false;
  const holds = new Set<HoldReason>();

  let hideDelayTimer: ReturnType<typeof setTimeout> | null = null;
  let transitionTimer: ReturnType<typeof setTimeout> | null = null;
  let edgeWakeTimer: ReturnType<typeof setTimeout> | null = null;

  function clearEdgeWakeTimer(): void {
    if (edgeWakeTimer !== null) {
      clearTimeout(edgeWakeTimer);
      edgeWakeTimer = null;
    }
  }

  function clearHideDelay(): void {
    if (hideDelayTimer !== null) {
      clearTimeout(hideDelayTimer);
      hideDelayTimer = null;
    }
  }

  function clearTransitionTimer(): void {
    if (transitionTimer !== null) {
      clearTimeout(transitionTimer);
      transitionTimer = null;
    }
  }

  function clearAllTimers(): void {
    clearHideDelay();
    clearTransitionTimer();
    clearEdgeWakeTimer();
  }

  function isOverlayMode(): boolean {
    return !destroyed && enabled && !pinned;
  }

  function isSuspendedNow(): boolean {
    return suspendedFlag || (opts.isSuspended?.() ?? false);
  }

  function isPointInDrawer(clientX: number, clientY: number): boolean {
    const el = opts.getDrawerEl?.();
    if (!el || !el.isConnected) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    return (
      clientX >= rect.left &&
      clientX <= rect.right &&
      clientY >= rect.top &&
      clientY <= rect.bottom
    );
  }

  function hasAnyHold(): boolean {
    return holds.size > 0 || opts.isMenuOpen();
  }

  function onTrackedPointerMove(event: PointerEvent): void {
    lastPointer = { x: event.clientX, y: event.clientY };
    if (!isOverlayMode() || opts.isMenuOpen()) return;
    if (isSuspendedNow()) {
      clearEdgeWakeTimer();
      return;
    }

    if (state === "hidden" || state === "closing") {
      if (event.clientX >= 0 && event.clientX <= edgeWidthPx) {
        if (state === "closing") {
          clearEdgeWakeTimer();
          hold("edge");
        } else if (edgeWakeTimer === null) {
          edgeWakeTimer = setTimeout(() => {
            edgeWakeTimer = null;
            if (
              isOverlayMode() &&
              !opts.isMenuOpen() &&
              !isSuspendedNow() &&
              lastPointer !== null &&
              lastPointer.x >= 0 &&
              lastPointer.x <= edgeWidthPx
            ) {
              hold("edge");
            }
          }, EDGE_WAKE_DWELL_MS);
        }
      } else {
        clearEdgeWakeTimer();
      }
      return;
    }

    if (state !== "opening" && state !== "open") return;
    const insideDrawer = isPointInDrawer(event.clientX, event.clientY);
    const insideEdge = event.clientX >= 0 && event.clientX <= edgeWidthPx;
    if (insideDrawer) {
      pointerEnteredDrawer = true;
    }
    if (!insideDrawer && holds.has("drawer")) {
      holds.delete("drawer");
      maybeScheduleHide();
    }
    if (!insideEdge && holds.has("edge")) {
      holds.delete("edge");
      maybeScheduleHide();
    }
  }

  function onTrackedPointerUp(event: PointerEvent): void {
    lastPointer = { x: event.clientX, y: event.clientY };
    if (!isOverlayMode() || (state !== "opening" && state !== "open")) return;
    if (opts.isMenuOpen()) return;
    const insideDrawer = isPointInDrawer(event.clientX, event.clientY);
    const insideEdge = event.clientX >= 0 && event.clientX <= edgeWidthPx;
    if (!insideDrawer && !insideEdge) {
      holds.delete("drawer");
      holds.delete("edge");
      maybeScheduleHide();
    }
  }

  function syncPointerTracking(): void {
    const shouldTrack = isOverlayMode();
    if (typeof window === "undefined") return;
    if (shouldTrack && !trackingPointer) {
      trackingPointer = true;
      window.addEventListener("pointermove", onTrackedPointerMove, {
        passive: true,
      });
      window.addEventListener("pointerup", onTrackedPointerUp, {
        passive: true,
      });
      window.addEventListener("pointercancel", onTrackedPointerUp, {
        passive: true,
      });
    } else if (!shouldTrack && trackingPointer) {
      trackingPointer = false;
      window.removeEventListener("pointermove", onTrackedPointerMove);
      window.removeEventListener("pointerup", onTrackedPointerUp);
      window.removeEventListener("pointercancel", onTrackedPointerUp);
    }
  }

  function commit(next: DrawerState, forceNotify = false): void {
    if (destroyed) return;
    const changed = state !== next;
    state = next;
    syncPointerTracking();
    if (changed || forceNotify) {
      opts.onStateChange(next);
    }
  }

  function startOpening(): void {
    if (!isOverlayMode()) return;
    clearAllTimers();
    if (state === "open") return;
    commit("opening");
    transitionTimer = setTimeout(() => {
      transitionTimer = null;
      if (isOverlayMode() && state === "opening") {
        commit("open");
      }
    }, openAnimMs);
  }

  function startClosing(immediate = false): void {
    if (!isOverlayMode()) {
      clearAllTimers();
      return;
    }
    clearAllTimers();
    if (immediate || state === "hidden") {
      commit("hidden");
      return;
    }
    if (state === "closing") return;
    commit("closing");
    transitionTimer = setTimeout(() => {
      transitionTimer = null;
      if (isOverlayMode() && state === "closing") {
        commit("hidden");
      }
    }, closeAnimMs);
  }

  function maybeScheduleHide(): void {
    if (!isOverlayMode() || state === "hidden" || state === "closing") {
      clearHideDelay();
      return;
    }
    if (hasAnyHold()) {
      clearHideDelay();
      return;
    }
    clearHideDelay();
    hideDelayTimer = setTimeout(() => {
      hideDelayTimer = null;
      if (isOverlayMode() && !hasAnyHold()) {
        startClosing(false);
      }
    }, delayMs);
  }

  function forceClose(immediate = false): void {
    holds.clear();
    pointerEnteredDrawer = false;
    clearEdgeWakeTimer();
    if (!isOverlayMode()) return;
    startClosing(immediate);
  }

  function hold(reason: HoldReason): void {
    if (!isOverlayMode()) return;
    holds.add(reason);
    startOpening();
  }

  function release(reason: HoldReason): void {
    holds.delete(reason);
    if (!isOverlayMode()) return;
    maybeScheduleHide();
  }

  function reconcileAfterMenuClose(): void {
    holds.delete("menu");
    if (!isOverlayMode()) return;
    if (lastPointer) {
      const insideDrawer = isPointInDrawer(lastPointer.x, lastPointer.y);
      const insideEdge = lastPointer.x >= 0 && lastPointer.x <= edgeWidthPx;
      if (!insideDrawer) holds.delete("drawer");
      if (!insideEdge) holds.delete("edge");
    } else {
      holds.delete("drawer");
      holds.delete("edge");
    }
    maybeScheduleHide();
  }

  const unsubscribeMenu = subscribeMenuOpen((open) => {
    if (!isOverlayMode()) return;
    if (open) {
      holds.add("menu");
      clearHideDelay();
    } else {
      reconcileAfterMenuClose();
    }
  });

  return {
    getState(): DrawerState {
      return state;
    },

    sync(next: AutoHideSidebarSyncState): void {
      if (destroyed) return;
      const wasOverlay = enabled && !pinned;
      enabled = next.enabled;
      pinned = next.enabled && next.pinned;
      suspendedFlag = next.suspended;

      if (!enabled) {
        holds.clear();
        pointerEnteredDrawer = false;
        lastPointer = null;
        clearAllTimers();
        commit("hidden");
        return;
      }

      if (pinned) {
        holds.clear();
        pointerEnteredDrawer = false;
        lastPointer = null;
        clearAllTimers();
        commit("pinned");
        return;
      }

      // Transitioning from docked/pinned/disabled into overlay always starts cleanly hidden.
      if (!wasOverlay || state === "pinned") {
        holds.clear();
        pointerEnteredDrawer = false;
        lastPointer = null;
        clearAllTimers();
        commit("hidden");
        return;
      }

      // Entering a modal/focus/compare/task view clears transient overlay holds cleanly.
      if (suspendedFlag) {
        holds.clear();
        pointerEnteredDrawer = false;
        clearAllTimers();
        commit("hidden");
        return;
      }

      syncPointerTracking();
    },

    toggle(): void {
      if (!isOverlayMode()) return;
      if (state === "opening" || state === "open") {
        forceClose(false);
      } else {
        this.forceOpen();
      }
    },

    forceOpen(): void {
      if (!isOverlayMode()) return;
      holds.clear();
      clearAllTimers();
      lastPointer = null;
      pointerEnteredDrawer = false;
      holds.add("manual");
      commit("open", true);
    },

    reconcile(): void {
      if (!isOverlayMode()) return;
      holds.delete("edge");
      holds.delete("drawer");
      holds.delete("menu");
      pointerEnteredDrawer = false;
      clearEdgeWakeTimer();
      syncPointerTracking();
      if (!hasAnyHold() && (state === "opening" || state === "open")) {
        maybeScheduleHide();
      }
    },

    hideNow(immediate = false): void {
      forceClose(immediate);
    },

    reset(): void {
      if (destroyed) return;
      holds.clear();
      pointerEnteredDrawer = false;
      lastPointer = null;
      clearAllTimers();
      if (!enabled) {
        commit("hidden");
      } else if (pinned) {
        commit("pinned");
      } else {
        commit("hidden");
      }
    },

    enterEdge(): void {
      if (isSuspendedNow() || opts.isMenuOpen()) return;
      hold("edge");
    },

    leaveEdge(): void {
      release("edge");
    },

    enterDrawer(): void {
      pointerEnteredDrawer = true;
      hold("drawer");
    },

    leaveDrawer(): void {
      // Only dismiss a manually-opened drawer once the pointer has actually entered and exited it.
      if (pointerEnteredDrawer) {
        holds.delete("manual");
        pointerEnteredDrawer = false;
      }
      release("drawer");
    },

    setKeyboardFocus(focused: boolean): void {
      if (!isOverlayMode() || isSuspendedNow()) return;
      if (focused) hold("focus");
      else release("focus");
    },

    clearKeyboardFocus(): void {
      release("focus");
    },

    pointerDownOutside(): void {
      if (state === "opening" || state === "open") {
        forceClose(false);
      }
    },

    pointerLeaveWindow(): void {
      lastPointer = null;
      if (state === "opening" || state === "open") {
        forceClose(false);
      }
    },

    windowBlur(): void {
      lastPointer = null;
      if (state === "opening" || state === "open") {
        forceClose(false);
      }
    },

    destroy(): void {
      if (destroyed) return;
      destroyed = true;
      holds.clear();
      clearAllTimers();
      syncPointerTracking();
      unsubscribeMenu();
    },
  };
}
