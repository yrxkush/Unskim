<script lang="ts">
  import { flushSync, onMount } from "svelte";
  import type { TransitionConfig } from "svelte/transition";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import X from "@lucide/svelte/icons/x";
  import { formatDisplayFileName } from "$lib/fileLabels";
  import { motionDuration, motionEase } from "$lib/motion";
  import { extractPlainPreview, paneFolderLabel } from "$lib/previewText";
  import {
    DRAG_HYSTERESIS_PX,
    SPRING_DROP,
    SPRING_LIFT,
    SPRING_NEIGHBOUR,
    VelocityTracker,
    isSpringSettled,
    prefersReducedMotion,
    scheduleSpringTask,
    snapSpring,
    stepSpring,
    type Spring,
  } from "$lib/spring";
  import { buildTranslateSpringKeyframes } from "$lib/springKeyframes";
  import type { DocumentPaneState } from "$lib/types";

  type ElementAttachment = (node: HTMLElement) => () => void;

  const AUTO_SCROLL_EDGE_PX = 48;
  const AUTO_SCROLL_MAX_PX = 14;

  interface Props {
    panes: DocumentPaneState[];
    focusedPaneId: string | null;
    modifiedAtByFileId?: Record<number, number>;
    translucent?: boolean;
    flightControlled?: boolean;
    onOpenPane: (paneId: string) => void;
    onClosePane: (paneId: string) => void;
    onReorder: (ids: string[]) => void;
    onCloseView: () => void;
  }

  let {
    panes,
    focusedPaneId,
    modifiedAtByFileId = {},
    translucent = false,
    flightControlled = false,
    onOpenPane,
    onClosePane,
    onReorder,
    onCloseView,
  }: Props = $props();

  let cols = $derived(
    panes.length <= 4 ? 2 : panes.length <= 9 ? 3 : panes.length <= 12 ? 4 : 5,
  );
  let rows = $derived(Math.max(1, Math.ceil(panes.length / cols)));

  let selectedIndex = $state(0);
  let sectionEl = $state<HTMLElement | null>(null);
  let gridEl = $state<HTMLDivElement | null>(null);
  let proxyEl = $state<HTMLDivElement | null>(null);
  let proxyShadowEl = $state<HTMLDivElement | null>(null);

  const tileEls = new Map<string, HTMLElement>();
  const tileBtnEls = new Map<string, HTMLElement>();
  const tileAttachments = new Map<string, ElementAttachment>();
  const tileBtnAttachments = new Map<string, ElementAttachment>();

  let dragActive = $state(false);
  let gapPaneId = $state<string | null>(null);
  let proxyView = $state<{
    num: number;
    displayName: string;
    folder: string;
    modTime: string;
    preview: string;
    dirty: boolean;
    hasChanges: boolean;
    missing: boolean;
    width: number;
    height: number;
  } | null>(null);

  interface TileSnap {
    id: string;
    el: HTMLElement;
    slotIndex: number;
    left: number;
    docTop: number;
    width: number;
    height: number;
  }

  interface NeighborSpring {
    x: Spring;
    y: Spring;
  }

  interface ActiveDrag {
    phase: "dragging" | "settling";
    cancelled: boolean;
    paneId: string;
    pointerId: number;
    originalOrder: string[];
    virtualOrder: string[];
    slotRects: Array<{ left: number; docTop: number; width: number; height: number }>;
    snaps: Map<string, TileSnap>;
    neighborSprings: Map<string, NeighborSpring>;
    sectionTop: number;
    sectionBottom: number;
    maxScrollTop: number;
    currentScrollTop: number;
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

  let tileEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
      displayName: formatDisplayFileName(
        pane.fileName,
        pane.relPath,
        pane.projectName,
      ),
      isSelected: idx === selectedIndex,
      isFocused: pane.paneId === focusedPaneId,
      hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
      modTime:
        pane.indexedFileId !== null
          ? formatRelativeTime(modifiedAtByFileId[pane.indexedFileId])
          : "",
      folder: paneFolderLabel(pane),
      preview: extractPlainPreview(pane),
    })),
  );

  function taskViewTransition(_node: Element): TransitionConfig {
    return {
      duration: flightControlled ? 0 : motionDuration(),
      easing: motionEase,
      css: (t) => `opacity: ${t};`,
    };
  }

  export function getTileRects(): Map<string, DOMRect> {
    const out = new Map<string, DOMRect>();
    for (const [id, el] of tileEls) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) out.set(id, r);
    }
    return out;
  }

  export function getTileEl(paneId: string): HTMLElement | null {
    return tileEls.get(paneId) ?? null;
  }

  export function clearAllFlightStyles(): void {
    for (const el of tileEls.values()) {
      el.style.transform = "";
      el.style.opacity = "";
      el.style.willChange = "";
      el.style.transition = "";
    }
    if (sectionEl) {
      sectionEl.style.pointerEvents = "";
      sectionEl.style.opacity = "";
    }
  }

  export function setFlightInteractive(interactive: boolean): void {
    if (!sectionEl) return;
    sectionEl.style.pointerEvents = interactive ? "" : "none";
  }

  onMount(() => {
    const initialIdx = panes.findIndex((p) => p.paneId === focusedPaneId);
    selectedIndex = initialIdx >= 0 ? initialIdx : 0;
    queueMicrotask(() => {
      const target = panes[selectedIndex];
      if (target) tileBtnEls.get(target.paneId)?.focus();
      else sectionEl?.focus();
    });
    return () => {
      if (activeDrag) cancelSettleAnimations(activeDrag);
      clearAllDragListeners();
      activeDrag = null;
    };
  });

  $effect(() => {
    if (selectedIndex >= panes.length) {
      selectedIndex = Math.max(0, panes.length - 1);
    }
  });

  $effect(() => {
    const liveIds = new Set(panes.map((p) => p.paneId));
    for (const id of tileAttachments.keys()) {
      if (!liveIds.has(id)) tileAttachments.delete(id);
    }
    for (const id of tileBtnAttachments.keys()) {
      if (!liveIds.has(id)) tileBtnAttachments.delete(id);
    }
    if (activeDrag && !liveIds.has(activeDrag.paneId)) {
      flushSettleImmediately(true);
    }
  });

  function getTileAttachment(paneId: string): ElementAttachment {
    const cached = tileAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      tileEls.set(paneId, node);
      return () => {
        if (tileEls.get(paneId) === node) tileEls.delete(paneId);
      };
    };
    tileAttachments.set(paneId, attachment);
    return attachment;
  }

  function getTileBtnAttachment(paneId: string): ElementAttachment {
    const cached = tileBtnAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      tileBtnEls.set(paneId, node);
      return () => {
        if (tileBtnEls.get(paneId) === node) tileBtnEls.delete(paneId);
      };
    };
    tileBtnAttachments.set(paneId, attachment);
    return attachment;
  }

  function formatRelativeTime(unixSecs: number | undefined): string {
    if (!unixSecs) return "";
    const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSecs);
    if (diff < 60) return "now";
    if (diff < 3600) return `${Math.floor(diff / 60)}m`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
    return `${Math.floor(diff / 86400)}d`;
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

  function updateVirtualOrder(drag: ActiveDrag): boolean {
    const dragSnap = drag.snaps.get(drag.paneId);
    if (!dragSnap) return false;
    const cx = drag.proxyX + dragSnap.width / 2;
    const cy = drag.proxyY + dragSnap.height / 2 + drag.currentScrollTop;
    const curSlotIdx = drag.virtualOrder.indexOf(drag.paneId);
    if (curSlotIdx === -1) return false;

    let hitIdx = -1;
    for (let i = 0; i < drag.slotRects.length; i++) {
      if (i === curSlotIdx) continue;
      const r = drag.slotRects[i];
      const padX = Math.min(DRAG_HYSTERESIS_PX, r.width * 0.15);
      const padY = Math.min(DRAG_HYSTERESIS_PX, r.height * 0.15);
      if (
        cx >= r.left + padX &&
        cx <= r.left + r.width - padX &&
        cy >= r.docTop + padY &&
        cy <= r.docTop + r.height - padY
      ) {
        hitIdx = i;
        break;
      }
    }

    if (hitIdx === -1) return false;

    const [moved] = drag.virtualOrder.splice(curSlotIdx, 1);
    drag.virtualOrder.splice(hitIdx, 0, moved);

    if (drag.reduced) {
      for (let slotIdx = 0; slotIdx < drag.virtualOrder.length; slotIdx++) {
        const id = drag.virtualOrder[slotIdx];
        if (id === drag.paneId) continue;
        const snap = drag.snaps.get(id);
        const dest = drag.slotRects[slotIdx];
        if (!snap || !dest) continue;
        const dx = dest.left - snap.left;
        const dy = dest.docTop - snap.docTop;
        snap.el.style.transform =
          Math.abs(dx) < 0.25 && Math.abs(dy) < 0.25
            ? ""
            : `translate3d(${dx.toFixed(2)}px, ${dy.toFixed(2)}px, 0)`;
      }
    }
    return true;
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

    const changed =
      !cancelled &&
      drag.virtualOrder.length === drag.originalOrder.length &&
      drag.virtualOrder.some((id, idx) => id !== drag.originalOrder[idx]);

    if (changed) {
      const nextSelected = drag.virtualOrder.indexOf(drag.paneId);
      flushSync(() => {
        if (nextSelected >= 0) selectedIndex = nextSelected;
        onReorder(drag.virtualOrder);
      });
    } else if (cancelled) {
      const restored = drag.originalOrder.indexOf(drag.paneId);
      if (restored >= 0) selectedIndex = restored;
    }

    for (const el of tileEls.values()) {
      el.style.transform = "";
      el.classList.remove("tile-gap");
    }
    if (proxyEl) {
      proxyEl.style.pointerEvents = "none";
      proxyEl.style.transform = "";
    }
    if (proxyShadowEl) {
      proxyShadowEl.style.opacity = "0";
    }
    dragActive = false;
    gapPaneId = null;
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

      if (drag.phase === "dragging" && sectionEl && drag.maxScrollTop > 0) {
        let deltaY = 0;
        if (drag.pointerClientY < drag.sectionTop + AUTO_SCROLL_EDGE_PX) {
          const ratio = Math.min(
            1,
            (drag.sectionTop + AUTO_SCROLL_EDGE_PX - drag.pointerClientY) /
              AUTO_SCROLL_EDGE_PX,
          );
          deltaY = -Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        } else if (
          drag.pointerClientY >
          drag.sectionBottom - AUTO_SCROLL_EDGE_PX
        ) {
          const ratio = Math.min(
            1,
            (drag.pointerClientY - (drag.sectionBottom - AUTO_SCROLL_EDGE_PX)) /
              AUTO_SCROLL_EDGE_PX,
          );
          deltaY = Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        }
        if (deltaY !== 0) {
          const nextScroll = Math.max(
            0,
            Math.min(drag.maxScrollTop, drag.currentScrollTop + deltaY),
          );
          if (nextScroll !== drag.currentScrollTop) {
            drag.currentScrollTop = nextScroll;
            sectionEl.scrollTop = nextScroll;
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
        for (let slotIdx = 0; slotIdx < drag.virtualOrder.length; slotIdx++) {
          const id = drag.virtualOrder[slotIdx];
          if (id === drag.paneId) continue;
          const snap = drag.snaps.get(id);
          const spring = drag.neighborSprings.get(id);
          const dest = drag.slotRects[slotIdx];
          if (!snap || !spring || !dest) continue;
          const targetDx = dest.left - snap.left;
          const targetDy = dest.docTop - snap.docTop;
          const settledX = isSpringSettled(spring.x, targetDx);
          const settledY = isSpringSettled(spring.y, targetDy);
          if (settledX && settledY) {
            if (
              spring.x.x !== targetDx ||
              spring.y.x !== targetDy ||
              spring.x.v !== 0 ||
              spring.y.v !== 0
            ) {
              snapSpring(spring.x, targetDx);
              snapSpring(spring.y, targetDy);
              snap.el.style.transform =
                Math.abs(targetDx) < 0.25 && Math.abs(targetDy) < 0.25
                  ? ""
                  : `translate3d(${targetDx.toFixed(2)}px, ${targetDy.toFixed(2)}px, 0)`;
            }
          } else {
            stepSpring(
              spring.x,
              targetDx,
              SPRING_NEIGHBOUR.response,
              SPRING_NEIGHBOUR.bounce,
              dt,
            );
            stepSpring(
              spring.y,
              targetDy,
              SPRING_NEIGHBOUR.response,
              SPRING_NEIGHBOUR.bounce,
              dt,
            );
            snap.el.style.transform = `translate3d(${spring.x.x.toFixed(2)}px, ${spring.y.x.toFixed(2)}px, 0)`;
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
      drag.virtualOrder = [...drag.originalOrder];
    }
    if (drag.reduced || !proxyEl || typeof proxyEl.animate !== "function") {
      flushSettleImmediately(cancelled);
      return;
    }

    const durationMs = 320;
    const token = drag.settleToken + 1;
    drag.settleToken = token;
    drag.settleAnimations = [];
    drag.phase = "settling";
    dragActive = false;
    proxyEl.style.pointerEvents = "auto";

    const curSlotIdx = drag.virtualOrder.indexOf(drag.paneId);
    const dest = drag.slotRects[curSlotIdx] ?? drag.snaps.get(drag.paneId);
    const targetX = dest?.left ?? drag.proxyX;
    const targetY = (dest?.docTop ?? 0) - drag.currentScrollTop;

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

    for (let slotIdx = 0; slotIdx < drag.virtualOrder.length; slotIdx++) {
      const id = drag.virtualOrder[slotIdx];
      if (id === drag.paneId) continue;
      const snap = drag.snaps.get(id);
      const spring = drag.neighborSprings.get(id);
      const slotDest = drag.slotRects[slotIdx];
      if (!snap || !spring || !slotDest) continue;
      const fromDx = spring.x.x;
      const fromDy = spring.y.x;
      const targetDx = slotDest.left - snap.left;
      const targetDy = slotDest.docTop - snap.docTop;
      if (
        Math.abs(targetDx - fromDx) < 0.25 &&
        Math.abs(targetDy - fromDy) < 0.25
      ) {
        snapSpring(spring.x, targetDx);
        snapSpring(spring.y, targetDy);
        snap.el.style.transform =
          Math.abs(targetDx) < 0.25 && Math.abs(targetDy) < 0.25
            ? ""
            : `translate3d(${targetDx.toFixed(2)}px, ${targetDy.toFixed(2)}px, 0)`;
        continue;
      }
      if (typeof snap.el.animate === "function") {
        anims.push(
          snap.el.animate(
            buildTranslateSpringKeyframes(fromDx, fromDy, targetDx, targetDy, {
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
          Math.abs(targetDx) < 0.25 && Math.abs(targetDy) < 0.25
            ? ""
            : `translate3d(${targetDx.toFixed(2)}px, ${targetDy.toFixed(2)}px, 0)`;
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

    drag.velocity.reset(drag.pointerClientX, drag.pointerClientY);
  }

  function handleProxyPointerDown(event: PointerEvent): void {
    const drag = activeDrag;
    if (!drag || drag.phase !== "settling" || event.button !== 0 || !proxyEl) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();

    const proxyRect = proxyEl.getBoundingClientRect();
    const dragSnap = drag.snaps.get(drag.paneId);
    const baseW = dragSnap?.width ?? proxyView?.width ?? proxyRect.width;
    const baseH = dragSnap?.height ?? proxyView?.height ?? proxyRect.height;
    const liveProxyX = proxyRect.left + proxyRect.width / 2 - baseW / 2;
    const liveProxyY = proxyRect.top + proxyRect.height / 2 - baseH / 2;
    const liveScale = baseW > 0 ? Math.max(1, proxyRect.width / baseW) : 1;
    const liveShadow = proxyShadowEl
      ? Number.parseFloat(getComputedStyle(proxyShadowEl).opacity) || 0
      : 0;
    const liveNeighbors = new Map<string, { dx: number; dy: number }>();
    for (const [id, snap] of drag.snaps) {
      if (id === drag.paneId) continue;
      const t = getComputedStyle(snap.el).transform;
      const m = t && t !== "none" ? new DOMMatrixReadOnly(t) : null;
      liveNeighbors.set(id, { dx: m ? m.m41 : 0, dy: m ? m.m42 : 0 });
    }

    cancelSettleAnimations(drag);

    for (const [id, pos] of liveNeighbors) {
      const spring = drag.neighborSprings.get(id);
      if (spring) {
        spring.x.x = pos.dx;
        spring.x.v = 0;
        spring.y.x = pos.dy;
        spring.y.v = 0;
      }
      const snap = drag.snaps.get(id);
      if (snap) {
        snap.el.style.transform =
          Math.abs(pos.dx) < 0.25 && Math.abs(pos.dy) < 0.25
            ? ""
            : `translate3d(${pos.dx.toFixed(2)}px, ${pos.dy.toFixed(2)}px, 0)`;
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

  function handleGripPointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2 || !gridEl || !sectionEl) return;
    if (activeDrag) {
      flushSettleImmediately(false);
    }

    const tileEl = tileEls.get(paneId);
    const entry = tileEntries.find((e) => e.pane.paneId === paneId);
    if (!tileEl || !entry) return;
    event.preventDefault();
    event.stopPropagation();

    const sectionRect = sectionEl.getBoundingClientRect();
    const startScrollTop = sectionEl.scrollTop;
    const maxScrollTop = Math.max(0, sectionEl.scrollHeight - sectionEl.clientHeight);

    const snaps = new Map<string, TileSnap>();
    const slotRects: Array<{
      left: number;
      docTop: number;
      width: number;
      height: number;
    }> = [];
    const orderedIds: string[] = [];
    const neighborSprings = new Map<string, NeighborSpring>();

    panes.forEach((pane, idx) => {
      const el = tileEls.get(pane.paneId);
      if (!el) return;
      const r = el.getBoundingClientRect();
      const docTop = r.top + startScrollTop;
      slotRects.push({
        left: r.left,
        docTop,
        width: r.width,
        height: r.height,
      });
      snaps.set(pane.paneId, {
        id: pane.paneId,
        el,
        slotIndex: idx,
        left: r.left,
        docTop,
        width: r.width,
        height: r.height,
      });
      orderedIds.push(pane.paneId);
      if (pane.paneId !== paneId) {
        neighborSprings.set(pane.paneId, {
          x: { x: 0, v: 0 },
          y: { x: 0, v: 0 },
        });
      }
    });

    const dragSnap = snaps.get(paneId);
    if (!dragSnap || orderedIds.length < 2) return;

    const drag: ActiveDrag = {
      phase: "dragging",
      cancelled: false,
      paneId,
      pointerId: event.pointerId,
      originalOrder: [...orderedIds],
      virtualOrder: [...orderedIds],
      slotRects,
      snaps,
      neighborSprings,
      sectionTop: sectionRect.top,
      sectionBottom: sectionRect.bottom,
      maxScrollTop,
      currentScrollTop: startScrollTop,
      grabOffsetX: event.clientX - dragSnap.left,
      grabOffsetY: event.clientY - (dragSnap.docTop - startScrollTop),
      pointerClientX: event.clientX,
      pointerClientY: event.clientY,
      proxyX: dragSnap.left,
      proxyY: dragSnap.docTop - startScrollTop,
      proxyXSpring: { x: dragSnap.left, v: 0 },
      proxyYSpring: { x: dragSnap.docTop - startScrollTop, v: 0 },
      scaleSpring: { x: 1, v: 0 },
      shadowSpring: { x: 0, v: 0 },
      velocity: new VelocityTracker(),
      reduced: prefersReducedMotion(),
      settleAnimations: [],
      settleToken: 0,
    };
    activeDrag = drag;

    flushSync(() => {
      dragActive = true;
      gapPaneId = paneId;
      proxyView = {
        num: entry.idx + 1,
        displayName: entry.displayName,
        folder: entry.folder,
        modTime: entry.modTime,
        preview: entry.preview,
        dirty: entry.pane.editorDirty,
        hasChanges: entry.hasChanges,
        missing: entry.pane.fileMissing,
        width: dragSnap.width,
        height: dragSnap.height,
      };
    });

    applyProxyVisual(drag);
    attachDragWindowListeners(drag);
    ensureDragLoop();
  }

  function handleGripKeydown(paneId: string, event: KeyboardEvent): void {
    if (
      !event.altKey ||
      (event.key !== "ArrowLeft" && event.key !== "ArrowRight")
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const ids = panes.map((p) => p.paneId);
    const curIdx = ids.indexOf(paneId);
    const nextIdx =
      event.key === "ArrowLeft"
        ? Math.max(0, curIdx - 1)
        : Math.min(ids.length - 1, curIdx + 1);
    if (curIdx === -1 || nextIdx === curIdx) return;
    const next = [...ids];
    const [moved] = next.splice(curIdx, 1);
    next.splice(nextIdx, 0, moved);
    selectedIndex = nextIdx;
    onReorder(next);
  }

  function handleTileClick(paneId: string): void {
    onOpenPane(paneId);
  }

  function moveSelection(nextIdx: number): void {
    const clamped = Math.max(0, Math.min(panes.length - 1, nextIdx));
    selectedIndex = clamped;
    const target = panes[clamped];
    if (target) tileBtnEls.get(target.paneId)?.focus();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCloseView();
      return;
    }
    if (event.metaKey || event.ctrlKey) return;

    if (
      event.altKey &&
      (event.key === "ArrowLeft" || event.key === "ArrowRight")
    ) {
      event.preventDefault();
      event.stopPropagation();
      const pane = panes[selectedIndex];
      if (!pane) return;
      const ids = panes.map((p) => p.paneId);
      const nextIdx =
        event.key === "ArrowLeft"
          ? Math.max(0, selectedIndex - 1)
          : Math.min(ids.length - 1, selectedIndex + 1);
      if (nextIdx === selectedIndex) return;
      const next = [...ids];
      const [moved] = next.splice(selectedIndex, 1);
      next.splice(nextIdx, 0, moved);
      selectedIndex = nextIdx;
      onReorder(next);
      return;
    }

    if (event.key === "ArrowRight") {
      event.preventDefault();
      moveSelection(selectedIndex + 1);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      moveSelection(selectedIndex - 1);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      moveSelection(selectedIndex + cols);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      moveSelection(selectedIndex - cols);
    } else if (event.key === "Enter" || event.key === " ") {
      if (
        (event.target as HTMLElement | null)?.closest(".tile-close-btn") ||
        (event.target as HTMLElement | null)?.closest(".tile-grip-btn")
      ) {
        return;
      }
      const target = panes[selectedIndex];
      if (!target) return;
      event.preventDefault();
      onOpenPane(target.paneId);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class={["task-view", { translucent, dragging: dragActive }]}
  aria-label="Task view"
  tabindex="-1"
  bind:this={sectionEl}
  transition:taskViewTransition
  onkeydown={handleKeydown}
>
  <div
    class="task-grid"
    style:grid-template-columns={`repeat(${cols}, minmax(0, 1fr))`}
    style:grid-template-rows={`repeat(${rows}, minmax(0, 1fr))`}
    bind:this={gridEl}
  >
    {#each tileEntries as entry (entry.pane.paneId)}
      <article
        class={[
          "task-tile",
          {
            selected: entry.isSelected,
            focused: entry.isFocused,
            "tile-gap": gapPaneId === entry.pane.paneId,
          },
        ]}
        data-pane-id={entry.pane.paneId}
        {@attach getTileAttachment(entry.pane.paneId)}
      >
        <button
          type="button"
          class="tile-open-btn"
          tabindex={entry.isSelected ? 0 : -1}
          aria-label={`${entry.idx + 1}. ${entry.displayName}`}
          {@attach getTileBtnAttachment(entry.pane.paneId)}
          onfocus={() => (selectedIndex = entry.idx)}
          onclick={() => handleTileClick(entry.pane.paneId)}
        >
          <span class="tile-header">
            <span class="tile-num">{entry.idx + 1}</span>
            <span class="tile-name">{entry.displayName}</span>
            {#if entry.pane.editorDirty}
              <span class="tile-dot dot-unsaved" aria-label="Unsaved"></span>
            {/if}
            {#if entry.hasChanges}
              <span class="tile-dot dot-changed" aria-label="Changed"></span>
            {/if}
            {#if entry.pane.fileMissing}
              <span class="tile-missing">missing</span>
            {/if}
          </span>

          <span class="tile-meta">
            <span class="tile-folder">{entry.folder}</span>
            {#if entry.modTime}
              <span class="tile-time">{entry.modTime}</span>
            {/if}
          </span>

          <span class="tile-preview">{entry.preview}</span>
        </button>

        <button
          type="button"
          class="tile-grip-btn"
          aria-label={`Reorder ${entry.displayName}`}
          title="Drag to reorder (or Alt+Arrow)"
          onpointerdown={(e) => handleGripPointerDown(entry.pane.paneId, e)}
          onkeydown={(e) => handleGripKeydown(entry.pane.paneId, e)}
        >
          <GripVertical size={16} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="tile-close-btn"
          aria-label={`Close ${entry.displayName}`}
          onclick={() => onClosePane(entry.pane.paneId)}
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </article>
    {/each}
  </div>
</section>

{#if proxyView}
  <div
    class="task-proxy-tile"
    style:width={`${proxyView.width}px`}
    style:height={`${proxyView.height}px`}
    aria-hidden="true"
    bind:this={proxyEl}
    onpointerdown={handleProxyPointerDown}
  >
    <div class="task-proxy-shadow" bind:this={proxyShadowEl}></div>
    <div class="tile-open-btn proxy-inner">
      <span class="tile-header">
        <span class="tile-num">{proxyView.num}</span>
        <span class="tile-name">{proxyView.displayName}</span>
        {#if proxyView.dirty}
          <span class="tile-dot dot-unsaved"></span>
        {/if}
        {#if proxyView.hasChanges}
          <span class="tile-dot dot-changed"></span>
        {/if}
        {#if proxyView.missing}
          <span class="tile-missing">missing</span>
        {/if}
      </span>
      <span class="tile-meta">
        <span class="tile-folder">{proxyView.folder}</span>
        {#if proxyView.modTime}
          <span class="tile-time">{proxyView.modTime}</span>
        {/if}
      </span>
      <span class="tile-preview">{proxyView.preview}</span>
    </div>
  </div>
{/if}

<style>
  .task-view {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    padding: 16px;
    background: var(--sidebar);
    overflow-y: auto;
  }

  .task-view.translucent {
    background: transparent;
  }

  .task-view.dragging {
    cursor: grabbing;
    user-select: none;
  }

  .task-grid {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: grid;
    gap: 12px;
  }

  .task-tile {
    position: relative;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--reader);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    contain: layout paint style;
    transition: background-color var(--motion-duration, 200ms)
      var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
  }

  .task-view.translucent .task-tile {
    background: color-mix(in srgb, var(--reader) 48%, transparent);
  }

  .task-tile:hover {
    background: var(--list);
  }

  .task-view.translucent .task-tile:hover {
    background: color-mix(in srgb, var(--selected) 48%, transparent);
  }

  .task-tile.selected {
    border-color: var(--accent);
    outline: 2px solid color-mix(in srgb, var(--accent) 45%, transparent);
    outline-offset: -1px;
  }

  .task-tile.tile-gap {
    opacity: 0.35;
  }

  .task-proxy-tile {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 90;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--accent);
    border-radius: 8px;
    background: var(--reader);
    color: var(--text);
    pointer-events: none;
    transform-origin: center center;
    will-change: transform;
    contain: layout style;
  }

  .task-proxy-shadow {
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: 8px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.24);
    opacity: 0;
    pointer-events: none;
    will-change: opacity;
  }

  .proxy-inner {
    cursor: grabbing;
  }

  .tile-open-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: inherit;
    font-family: inherit;
    text-align: left;
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    cursor: pointer;
  }

  .tile-open-btn:focus-visible {
    outline: none;
  }

  .tile-header {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding-left: 30px;
    padding-right: 30px;
    flex-shrink: 0;
  }

  .tile-grip-btn {
    position: absolute;
    top: 8px;
    left: 8px;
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
    cursor: grab;
    touch-action: none;
    z-index: 2;
  }

  .tile-grip-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tile-grip-btn:active {
    cursor: grabbing;
    opacity: 0.72;
  }

  .tile-num {
    min-width: 20px;
    height: 20px;
    padding: 0 4px;
    border-radius: 4px;
    border: 1px solid var(--line);
    background: var(--list);
    color: var(--muted);
    font-family: var(--mono-font);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tile-name {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .dot-unsaved {
    background: var(--accent);
  }

  .dot-changed {
    background: transparent;
    border: 1.5px solid var(--accent);
  }

  .tile-missing {
    font-size: 11px;
    color: var(--muted);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
    flex-shrink: 0;
  }

  .tile-close-btn {
    position: absolute;
    top: 8px;
    right: 8px;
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
    z-index: 2;
  }

  .tile-close-btn:hover {
    background: var(--selected);
    color: var(--text);
  }

  .tile-close-btn:active {
    opacity: 0.72;
  }

  .tile-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
    color: var(--muted);
    flex-shrink: 0;
  }

  .tile-folder {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-time {
    font-family: var(--mono-font);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .tile-preview {
    flex: 1;
    min-height: 0;
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1.5;
    color: var(--muted);
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    overflow-wrap: anywhere;
  }
</style>
