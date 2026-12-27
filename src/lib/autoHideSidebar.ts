import { subscribeMenuOpen } from "./contextMenus";

export type DrawerState = "hidden" | "opening" | "open" | "closing" | "pinned";

type HoldReason = "edge" | "drawer" | "focus" | "manual" | "menu";

export interface AutoHideSidebarOptions {
  delayMs?: number;
  openAnimMs?: number;
  closeAnimMs?: number;
  edgeWidthPx?: number;
  isMenuOpen: () => boolean;
  isPointInDrawer?: (clientX: number, clientY: number) => boolean;
  onStateChange: (state: DrawerState) => void;
}

export interface AutoHideSidebarController {
  getState: () => DrawerState;
  configure: (enabled: boolean, pinned: boolean) => void;
  toggle: () => void;
  hideNow: () => void;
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
const DEFAULT_EDGE_WIDTH_PX = 6;

export function isDrawerOverlayShown(state: DrawerState): boolean {
  return state === "opening" || state === "open";
}

export function createAutoHideSidebar(
  opts: AutoHideSidebarOptions,
): AutoHideSidebarController {
  const delayMs = opts.delayMs ?? DEFAULT_HIDE_DELAY_MS;
  const openAnimMs = opts.openAnimMs ?? DEFAULT_OPEN_ANIM_MS;
  const closeAnimMs = opts.closeAnimMs ?? DEFAULT_CLOSE_ANIM_MS;
  const edgeWidthPx = opts.edgeWidthPx ?? DEFAULT_EDGE_WIDTH_PX;

  let enabled = false;
  let state: DrawerState = "hidden";
  let destroyed = false;
  let lastPointer: { x: number; y: number } | null = null;
  let trackingPointer = false;
  const holds = new Set<HoldReason>();

  let hideDelayTimer: ReturnType<typeof setTimeout> | null = null;
  let transitionTimer: ReturnType<typeof setTimeout> | null = null;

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
  }

  function hasAnyHold(): boolean {
    return holds.size > 0 || opts.isMenuOpen();
  }

  function onTrackedPointerMove(event: PointerEvent): void {
    lastPointer = { x: event.clientX, y: event.clientY };
    if (state !== "opening" && state !== "open") return;
    if (opts.isMenuOpen()) return;
    if (!opts.isPointInDrawer) return;
    const insideDrawer = opts.isPointInDrawer(event.clientX, event.clientY);
    const insideEdge = event.clientX <= edgeWidthPx;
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
    if (state !== "opening" && state !== "open") return;
    if (opts.isMenuOpen()) return;
    if (!opts.isPointInDrawer) return;
    const insideDrawer = opts.isPointInDrawer(event.clientX, event.clientY);
    const insideEdge = event.clientX <= edgeWidthPx;
    if (!insideDrawer && !insideEdge) {
      holds.delete("drawer");
      holds.delete("edge");
      maybeScheduleHide();
    }
  }

  function syncPointerTracking(): void {
    const shouldTrack =
      !destroyed && enabled && (state === "opening" || state === "open");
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

  function setState(next: DrawerState): void {
    if (destroyed || state === next) return;
    state = next;
    syncPointerTracking();
    opts.onStateChange(next);
  }

  function startOpening(): void {
    if (destroyed || !enabled || state === "pinned") return;
    clearAllTimers();
    if (state === "open") return;
    setState("opening");
    transitionTimer = setTimeout(() => {
      transitionTimer = null;
      if (!destroyed && enabled && state === "opening") {
        setState("open");
      }
    }, openAnimMs);
  }

  function startClosing(): void {
    if (destroyed || !enabled || state === "pinned" || state === "hidden") {
      clearAllTimers();
      return;
    }
    clearAllTimers();
    if (state === "closing") return;
    setState("closing");
    transitionTimer = setTimeout(() => {
      transitionTimer = null;
      if (!destroyed && state === "closing") {
        setState("hidden");
      }
    }, closeAnimMs);
  }

  function maybeScheduleHide(): void {
    if (
      destroyed ||
      !enabled ||
      state === "pinned" ||
      state === "hidden" ||
      state === "closing"
    ) {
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
      if (!destroyed && enabled && !hasAnyHold()) {
        startClosing();
      }
    }, delayMs);
  }

  function forceClose(): void {
    if (destroyed || !enabled || state === "pinned") return;
    holds.delete("edge");
    holds.delete("drawer");
    holds.delete("focus");
    holds.delete("manual");
    if (opts.isMenuOpen()) {
      clearHideDelay();
      return;
    }
    startClosing();
  }

  function hold(reason: HoldReason): void {
    if (destroyed || !enabled || state === "pinned") return;
    holds.add(reason);
    startOpening();
  }

  function release(reason: HoldReason): void {
    holds.delete(reason);
    if (destroyed || !enabled || state === "pinned") return;
    maybeScheduleHide();
  }

  function reconcileAfterMenuClose(): void {
    holds.delete("menu");
    if (destroyed || !enabled || state === "pinned") return;
    // Modal native menus can swallow pointerleave; verify pointer bounds before staying open.
    if (opts.isPointInDrawer && lastPointer) {
      const insideDrawer = opts.isPointInDrawer(lastPointer.x, lastPointer.y);
      const insideEdge = lastPointer.x <= edgeWidthPx;
      if (!insideDrawer) holds.delete("drawer");
      if (!insideEdge) holds.delete("edge");
    } else if (opts.isPointInDrawer && !lastPointer) {
      holds.delete("drawer");
      holds.delete("edge");
    }
    maybeScheduleHide();
  }

  const unsubscribeMenu = subscribeMenuOpen((open) => {
    if (destroyed || !enabled || state === "pinned") return;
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

    configure(nextEnabled: boolean, nextPinned: boolean): void {
      if (destroyed) return;
      const wasEnabled = enabled;
      enabled = nextEnabled;
      if (!enabled) {
        holds.clear();
        clearAllTimers();
        lastPointer = null;
        setState("hidden");
        return;
      }
      if (nextPinned) {
        holds.clear();
        clearAllTimers();
        setState("pinned");
        return;
      }
      if (state === "pinned") {
        // Unpinning always starts clean so stale focus/hover never locks the drawer open.
        holds.clear();
        clearAllTimers();
        startClosing();
      } else if (!wasEnabled) {
        holds.clear();
        clearAllTimers();
        setState("hidden");
      }
    },

    toggle(): void {
      if (destroyed || !enabled || state === "pinned") return;
      if (state === "opening" || state === "open") {
        forceClose();
      } else {
        hold("manual");
      }
    },

    hideNow(): void {
      forceClose();
    },

    enterEdge(): void {
      hold("edge");
    },

    leaveEdge(): void {
      release("edge");
    },

    enterDrawer(): void {
      hold("drawer");
    },

    leaveDrawer(): void {
      holds.delete("manual");
      release("drawer");
    },

    setKeyboardFocus(focused: boolean): void {
      if (focused) hold("focus");
      else release("focus");
    },

    clearKeyboardFocus(): void {
      release("focus");
    },

    pointerDownOutside(): void {
      if (state === "opening" || state === "open") {
        forceClose();
      }
    },

    pointerLeaveWindow(): void {
      lastPointer = null;
      forceClose();
    },

    windowBlur(): void {
      lastPointer = null;
      forceClose();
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
