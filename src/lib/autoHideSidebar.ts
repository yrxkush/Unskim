import { subscribeMenuOpen } from "./contextMenus";

export interface AutoHideSidebarOptions {
  delayMs?: number;
  isMenuOpen: () => boolean;
  onVisibleChange: (visible: boolean) => void;
}

export interface AutoHideSidebarController {
  setEnabled: (enabled: boolean) => void;
  enterEdge: () => void;
  leaveEdge: () => void;
  enterSidebar: () => void;
  leaveSidebar: () => void;
  setFocusInside: (focused: boolean) => void;
  destroy: () => void;
}

const DEFAULT_HIDE_DELAY_MS = 300;

export function createAutoHideSidebar(
  opts: AutoHideSidebarOptions,
): AutoHideSidebarController {
  const delayMs = opts.delayMs ?? DEFAULT_HIDE_DELAY_MS;

  let enabled = false;
  let visible = false;
  let inEdge = false;
  let inSidebar = false;
  let focusInside = false;
  let destroyed = false;
  let hideTimer: ReturnType<typeof setTimeout> | null = null;

  function clearTimer(): void {
    if (hideTimer !== null) {
      clearTimeout(hideTimer);
      hideTimer = null;
    }
  }

  function setVisible(next: boolean): void {
    if (destroyed || visible === next) return;
    visible = next;
    opts.onVisibleChange(next);
  }

  function shouldStayOpen(): boolean {
    return inEdge || inSidebar || focusInside || opts.isMenuOpen();
  }

  function reveal(): void {
    if (destroyed || !enabled) return;
    clearTimer();
    setVisible(true);
  }

  function scheduleHide(): void {
    if (destroyed || !enabled || !visible) {
      clearTimer();
      return;
    }
    if (shouldStayOpen()) {
      clearTimer();
      return;
    }
    clearTimer();
    hideTimer = setTimeout(() => {
      hideTimer = null;
      if (!destroyed && enabled && !shouldStayOpen()) {
        setVisible(false);
      }
    }, delayMs);
  }

  const unsubscribeMenu = subscribeMenuOpen((open) => {
    if (destroyed || !enabled) return;
    if (open) {
      clearTimer();
    } else {
      scheduleHide();
    }
  });

  return {
    setEnabled(next: boolean): void {
      if (destroyed) return;
      enabled = next;
      clearTimer();
      if (!enabled) {
        inEdge = false;
        inSidebar = false;
        focusInside = false;
        setVisible(false);
        return;
      }
      setVisible(shouldStayOpen());
    },

    enterEdge(): void {
      inEdge = true;
      reveal();
    },

    leaveEdge(): void {
      inEdge = false;
      scheduleHide();
    },

    enterSidebar(): void {
      inSidebar = true;
      reveal();
    },

    leaveSidebar(): void {
      inSidebar = false;
      scheduleHide();
    },

    setFocusInside(focused: boolean): void {
      focusInside = focused;
      if (focused) {
        reveal();
      } else {
        scheduleHide();
      }
    },

    destroy(): void {
      if (destroyed) return;
      destroyed = true;
      clearTimer();
      unsubscribeMenu();
    },
  };
}
