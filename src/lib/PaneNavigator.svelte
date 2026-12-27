<script lang="ts">
  import { flushSync, onMount } from "svelte";
  import { formatDisplayFileName } from "$lib/fileLabels";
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

  const DRAG_THRESHOLD_PX = 5;
  const AUTO_SCROLL_EDGE_PX = 40;
  const AUTO_SCROLL_MAX_PX = 12;

  interface Props {
    panes: DocumentPaneState[];
    focusedPaneId: string | null;
    visiblePaneIds?: string[];
    minimizedPaneIds?: string[];
    translucent?: boolean;
    onSelectPane: (paneId: string) => void;
    onReorder: (ids: string[]) => void;
    onContextMenu?: (event: MouseEvent) => void;
  }

  let {
    panes,
    focusedPaneId,
    visiblePaneIds = [],
    minimizedPaneIds = [],
    translucent = false,
    onSelectPane,
    onReorder,
    onContextMenu,
  }: Props = $props();

  let visibleSet = $derived(new Set(visiblePaneIds));
  let minimizedSet = $derived(new Set(minimizedPaneIds));

  let navEl = $state<HTMLElement | null>(null);
  let trackEl = $state<HTMLDivElement | null>(null);
  let proxyEl = $state<HTMLDivElement | null>(null);
  let proxyShadowEl = $state<HTMLDivElement | null>(null);

  const chipEls = new Map<string, HTMLElement>();
  const chipAttachments = new Map<string, ElementAttachment>();

  let dragActive = $state(false);
  let gapPaneId = $state<string | null>(null);
  let proxyView = $state<{
    displayName: string;
    dirty: boolean;
    hasChanges: boolean;
    width: number;
    height: number;
  } | null>(null);

  interface ChipSnap {
    id: string;
    el: HTMLElement;
    docLeft: number;
    top: number;
    width: number;
    height: number;
  }

  interface ActiveDrag {
    phase: "pending" | "dragging" | "settling";
    cancelled: boolean;
    paneId: string;
    pointerId: number;
    startX: number;
    startY: number;
    originalOrder: string[];
    virtualOrder: string[];
    snaps: Map<string, ChipSnap>;
    targetDocLefts: Map<string, number>;
    neighborSprings: Map<string, Spring>;
    gapPx: number;
    trackStartDocLeft: number;
    navLeft: number;
    navRight: number;
    maxScrollLeft: number;
    currentScrollLeft: number;
    grabOffsetX: number;
    grabOffsetY: number;
    pointerClientX: number;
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
  let suppressNextClick = false;

  onMount(() => {
    return () => {
      if (activeDrag) cancelSettleAnimations(activeDrag);
      clearAllDragListeners();
      activeDrag = null;
    };
  });

  let chipEntries = $derived(
    panes.map((pane, idx) => ({
      pane,
      idx,
      displayName: formatDisplayFileName(
        pane.fileName,
        pane.relPath,
        pane.projectName,
      ),
      isFocused: pane.paneId === focusedPaneId,
      isVisible: visibleSet.has(pane.paneId),
      isMinimized: minimizedSet.has(pane.paneId),
      hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
    })),
  );

  $effect(() => {
    const liveIds = new Set(panes.map((p) => p.paneId));
    for (const id of chipAttachments.keys()) {
      if (!liveIds.has(id)) chipAttachments.delete(id);
    }
    if (activeDrag && !liveIds.has(activeDrag.paneId)) {
      flushSettleImmediately(true);
    }
  });

  function getChipAttachment(paneId: string): ElementAttachment {
    const cached = chipAttachments.get(paneId);
    if (cached) return cached;
    const attachment: ElementAttachment = (node: HTMLElement) => {
      chipEls.set(paneId, node);
      return () => {
        if (chipEls.get(paneId) === node) {
          chipEls.delete(paneId);
        }
      };
    };
    chipAttachments.set(paneId, attachment);
    return attachment;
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
    let cursor = drag.trackStartDocLeft;
    drag.targetDocLefts.clear();
    for (const id of drag.virtualOrder) {
      const snap = drag.snaps.get(id);
      if (!snap) continue;
      drag.targetDocLefts.set(id, cursor);
      cursor += snap.width + drag.gapPx;
    }
  }

  function updateVirtualOrder(drag: ActiveDrag): boolean {
    const dragSnap = drag.snaps.get(drag.paneId);
    if (!dragSnap) return false;
    const proxyCenterX = drag.proxyX + dragSnap.width / 2;
    let moved = false;
    let curIdx = drag.virtualOrder.indexOf(drag.paneId);

    while (curIdx > 0) {
      const leftId = drag.virtualOrder[curIdx - 1];
      const leftSnap = drag.snaps.get(leftId);
      const leftDocLeft = drag.targetDocLefts.get(leftId);
      if (!leftSnap || leftDocLeft === undefined) break;
      const leftCenterX =
        leftDocLeft - drag.currentScrollLeft + leftSnap.width / 2;
      if (proxyCenterX < leftCenterX - DRAG_HYSTERESIS_PX) {
        drag.virtualOrder[curIdx - 1] = drag.paneId;
        drag.virtualOrder[curIdx] = leftId;
        computeTargetDocLefts(drag);
        curIdx -= 1;
        moved = true;
      } else {
        break;
      }
    }

    if (!moved) {
      while (curIdx >= 0 && curIdx < drag.virtualOrder.length - 1) {
        const rightId = drag.virtualOrder[curIdx + 1];
        const rightSnap = drag.snaps.get(rightId);
        const rightDocLeft = drag.targetDocLefts.get(rightId);
        if (!rightSnap || rightDocLeft === undefined) break;
        const rightCenterX =
          rightDocLeft - drag.currentScrollLeft + rightSnap.width / 2;
        if (proxyCenterX > rightCenterX + DRAG_HYSTERESIS_PX) {
          drag.virtualOrder[curIdx + 1] = drag.paneId;
          drag.virtualOrder[curIdx] = rightId;
          computeTargetDocLefts(drag);
          curIdx += 1;
          moved = true;
        } else {
          break;
        }
      }
    }

    if (moved && drag.reduced) {
      for (const [id, snap] of drag.snaps) {
        if (id === drag.paneId) continue;
        const dx = (drag.targetDocLefts.get(id) ?? snap.docLeft) - snap.docLeft;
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
    const wasDragging = drag.phase !== "pending";
    activeDrag = null;

    if (wasDragging) {
      const changed =
        !cancelled &&
        drag.virtualOrder.length === drag.originalOrder.length &&
        drag.virtualOrder.some((id, idx) => id !== drag.originalOrder[idx]);
      if (changed) {
        flushSync(() => {
          onReorder(drag.virtualOrder);
        });
      }
      for (const el of chipEls.values()) {
        el.style.transform = "";
        el.classList.remove("chip-gap");
      }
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
      if (!drag || drag.phase === "pending") {
        stopDragLoop = null;
        return false;
      }

      let keepRunning = false;

      if (drag.phase === "dragging" && navEl && drag.maxScrollLeft > 0) {
        let deltaX = 0;
        if (drag.pointerClientX < drag.navLeft + AUTO_SCROLL_EDGE_PX) {
          const ratio = Math.min(
            1,
            (drag.navLeft + AUTO_SCROLL_EDGE_PX - drag.pointerClientX) /
              AUTO_SCROLL_EDGE_PX,
          );
          deltaX = -Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        } else if (drag.pointerClientX > drag.navRight - AUTO_SCROLL_EDGE_PX) {
          const ratio = Math.min(
            1,
            (drag.pointerClientX - (drag.navRight - AUTO_SCROLL_EDGE_PX)) /
              AUTO_SCROLL_EDGE_PX,
          );
          deltaX = Math.ceil(ratio * AUTO_SCROLL_MAX_PX);
        }
        if (deltaX !== 0) {
          const nextScroll = Math.max(
            0,
            Math.min(drag.maxScrollLeft, drag.currentScrollLeft + deltaX),
          );
          if (nextScroll !== drag.currentScrollLeft) {
            drag.currentScrollLeft = nextScroll;
            navEl.scrollLeft = nextScroll;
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
        for (const [id, snap] of drag.snaps) {
          if (id === drag.paneId) continue;
          const spring = drag.neighborSprings.get(id);
          if (!spring) continue;
          const targetDx =
            (drag.targetDocLefts.get(id) ?? snap.docLeft) - snap.docLeft;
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

  function promotePendingToDrag(drag: ActiveDrag, event: PointerEvent): boolean {
    if (!navEl) return false;
    const navRect = navEl.getBoundingClientRect();
    const startScrollLeft = navEl.scrollLeft;
    const maxScrollLeft = Math.max(0, navEl.scrollWidth - navEl.clientWidth);

    const snaps = new Map<string, ChipSnap>();
    const orderedIds: string[] = [];
    const neighborSprings = new Map<string, Spring>();

    for (const pane of panes) {
      const el = chipEls.get(pane.paneId);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      snaps.set(pane.paneId, {
        id: pane.paneId,
        el,
        docLeft: rect.left + startScrollLeft,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      });
      orderedIds.push(pane.paneId);
      if (pane.paneId !== drag.paneId) {
        neighborSprings.set(pane.paneId, { x: 0, v: 0 });
      }
    }

    const dragSnap = snaps.get(drag.paneId);
    if (!dragSnap || orderedIds.length < 2) return false;

    const firstSnap = snaps.get(orderedIds[0])!;
    const secondSnap = snaps.get(orderedIds[1]);
    const gapPx = secondSnap
      ? Math.max(0, secondSnap.docLeft - (firstSnap.docLeft + firstSnap.width))
      : 6;

    const pane = panes.find((p) => p.paneId === drag.paneId);
    if (!pane) return false;

    drag.phase = "dragging";
    drag.originalOrder = [...orderedIds];
    drag.virtualOrder = [...orderedIds];
    drag.snaps = snaps;
    drag.neighborSprings = neighborSprings;
    drag.gapPx = gapPx;
    drag.trackStartDocLeft = firstSnap.docLeft;
    drag.navLeft = navRect.left;
    drag.navRight = navRect.right;
    drag.maxScrollLeft = maxScrollLeft;
    drag.currentScrollLeft = startScrollLeft;
    drag.grabOffsetX = drag.startX - (dragSnap.docLeft - startScrollLeft);
    drag.grabOffsetY = drag.startY - dragSnap.top;
    drag.pointerClientX = event.clientX;
    drag.proxyX = event.clientX - drag.grabOffsetX;
    drag.proxyY = dragSnap.top;
    drag.proxyXSpring = { x: drag.proxyX, v: 0 };
    drag.proxyYSpring = { x: drag.proxyY, v: 0 };
    drag.scaleSpring = { x: 1, v: 0 };
    drag.shadowSpring = { x: 0, v: 0 };
    drag.reduced = prefersReducedMotion();
    drag.velocity.reset(event.clientX, dragSnap.top);
    computeTargetDocLefts(drag);

    flushSync(() => {
      dragActive = true;
      gapPaneId = drag.paneId;
      proxyView = {
        displayName: formatDisplayFileName(
          pane.fileName,
          pane.relPath,
          pane.projectName,
        ),
        dirty: pane.editorDirty,
        hasChanges: pane.diff !== null && pane.diff.hunkCount > 0,
        width: dragSnap.width,
        height: dragSnap.height,
      };
    });

    applyProxyVisual(drag);
    ensureDragLoop();
    return true;
  }

  function beginSettle(cancelled: boolean): void {
    const drag = activeDrag;
    clearDragPointerListeners();
    stopDragLoopTask();
    if (!drag) return;
    if (drag.phase === "pending") {
      clearDragEscapeListener();
      activeDrag = null;
      return;
    }
    if (drag.phase === "settling") return;

    suppressNextClick = true;
    setTimeout(() => {
      suppressNextClick = false;
    }, 0);

    drag.cancelled = cancelled;
    if (cancelled) {
      drag.virtualOrder = [...drag.originalOrder];
      computeTargetDocLefts(drag);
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

    const dragSnap = drag.snaps.get(drag.paneId);
    const targetDocLeft =
      drag.targetDocLefts.get(drag.paneId) ?? dragSnap?.docLeft ?? 0;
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

    for (const [id, snap] of drag.snaps) {
      if (id === drag.paneId) continue;
      const spring = drag.neighborSprings.get(id);
      const fromDx = spring?.x ?? 0;
      const targetDx =
        (drag.targetDocLefts.get(id) ?? snap.docLeft) - snap.docLeft;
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

  function attachWindowListeners(): void {
    clearDragPointerListeners();
    const onWindowMove = (moveEvent: PointerEvent) => {
      const drag = activeDrag;
      if (!drag || moveEvent.pointerId !== drag.pointerId) return;
      if (drag.phase === "pending") {
        const dx = moveEvent.clientX - drag.startX;
        const dy = moveEvent.clientY - drag.startY;
        if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
        if (!promotePendingToDrag(drag, moveEvent)) {
          flushSettleImmediately(true);
          return;
        }
      }
      if (drag.phase !== "dragging") return;
      moveEvent.preventDefault();
      drag.pointerClientX = moveEvent.clientX;
      drag.proxyX = moveEvent.clientX - drag.grabOffsetX;
      drag.velocity.push(moveEvent.clientX, drag.proxyY, performance.now());
      applyProxyVisual(drag);
      if (updateVirtualOrder(drag) && !drag.reduced) {
        ensureDragLoop();
      }
    };
    const onWindowUp = (upEvent: PointerEvent) => {
      if (!activeDrag || upEvent.pointerId !== activeDrag.pointerId) return;
      beginSettle(false);
    };
    const onWindowCancel = (cancelEvent: PointerEvent) => {
      if (!activeDrag || cancelEvent.pointerId !== activeDrag.pointerId) return;
      beginSettle(true);
    };
    const onWindowBlur = () => {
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
    const liveNeighbors = new Map<string, number>();
    for (const [id, snap] of drag.snaps) {
      if (id === drag.paneId) continue;
      const t = getComputedStyle(snap.el).transform;
      const m = t && t !== "none" ? new DOMMatrixReadOnly(t) : null;
      liveNeighbors.set(id, m ? m.m41 : 0);
    }

    cancelSettleAnimations(drag);

    for (const [id, dx] of liveNeighbors) {
      const spring = drag.neighborSprings.get(id);
      if (spring) {
        spring.x = dx;
        spring.v = 0;
      }
      const snap = drag.snaps.get(id);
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
    drag.pointerClientX = event.clientX;
    drag.pointerId = event.pointerId;
    drag.cancelled = false;
    drag.phase = "dragging";
    dragActive = true;
    drag.velocity.reset(event.clientX, drag.proxyY);
    proxyEl.style.pointerEvents = "none";
    applyProxyVisual(drag);
    attachWindowListeners();
    ensureDragLoop();
  }

  function handlePointerDown(paneId: string, event: PointerEvent): void {
    if (event.button !== 0 || panes.length < 2 || !trackEl) return;
    if (activeDrag) {
      flushSettleImmediately(false);
    }

    activeDrag = {
      phase: "pending",
      cancelled: false,
      paneId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originalOrder: [],
      virtualOrder: [],
      snaps: new Map(),
      targetDocLefts: new Map(),
      neighborSprings: new Map(),
      gapPx: 6,
      trackStartDocLeft: 0,
      navLeft: 0,
      navRight: 0,
      maxScrollLeft: 0,
      currentScrollLeft: 0,
      grabOffsetX: 0,
      grabOffsetY: 0,
      pointerClientX: event.clientX,
      proxyX: 0,
      proxyY: 0,
      proxyXSpring: { x: 0, v: 0 },
      proxyYSpring: { x: 0, v: 0 },
      scaleSpring: { x: 1, v: 0 },
      shadowSpring: { x: 0, v: 0 },
      velocity: new VelocityTracker(),
      reduced: false,
      settleAnimations: [],
      settleToken: 0,
    };
    attachWindowListeners();
  }

  function handleChipClick(paneId: string): void {
    if (suppressNextClick) {
      suppressNextClick = false;
      return;
    }
    onSelectPane(paneId);
  }

  function handleChipKeydown(paneId: string, event: KeyboardEvent): void {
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
    onReorder(next);
  }

  function handleBarContextMenu(event: MouseEvent): void {
    if (!onContextMenu) return;
    event.preventDefault();
    event.stopPropagation();
    onContextMenu(event);
  }
</script>

<nav
  class={["pane-navigator", { translucent, dragging: dragActive }]}
  aria-label="Open panes navigator"
  bind:this={navEl}
  oncontextmenu={handleBarContextMenu}
>
  <div class="nav-track" bind:this={trackEl}>
    {#each chipEntries as entry (entry.pane.paneId)}
      <button
        type="button"
        class={[
          "nav-chip",
          {
            focused: entry.isFocused,
            visible: entry.isVisible,
            minimized: entry.isMinimized,
            "chip-gap": gapPaneId === entry.pane.paneId,
          },
        ]}
        title={`${entry.idx + 1}. ${entry.displayName}${entry.pane.relPath ? ` — ${entry.pane.relPath}` : ""}`}
        aria-current={entry.isFocused ? "true" : undefined}
        {@attach getChipAttachment(entry.pane.paneId)}
        onpointerdown={(e) => handlePointerDown(entry.pane.paneId, e)}
        onclick={() => handleChipClick(entry.pane.paneId)}
        onkeydown={(e) => handleChipKeydown(entry.pane.paneId, e)}
      >
        <span class="nav-name">{entry.displayName}</span>
        {#if entry.pane.editorDirty}
          <span class="nav-dot dot-unsaved" aria-label="Unsaved"></span>
        {/if}
        {#if entry.hasChanges}
          <span class="nav-dot dot-changed" aria-label="Changed"></span>
        {/if}
      </button>
    {/each}
  </div>
</nav>

{#if proxyView}
  <div
    class="nav-proxy-chip"
    style:width={`${proxyView.width}px`}
    style:height={`${proxyView.height}px`}
    aria-hidden="true"
    bind:this={proxyEl}
    onpointerdown={handleProxyPointerDown}
  >
    <div class="nav-proxy-shadow" bind:this={proxyShadowEl}></div>
    <span class="nav-name">{proxyView.displayName}</span>
    {#if proxyView.dirty}
      <span class="nav-dot dot-unsaved"></span>
    {/if}
    {#if proxyView.hasChanges}
      <span class="nav-dot dot-changed"></span>
    {/if}
  </div>
{/if}

<style>
  .pane-navigator {
    height: 36px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    padding: 0 8px;
    border-top: 1px solid var(--line);
    background: var(--list);
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
  }

  .pane-navigator::-webkit-scrollbar {
    display: none;
  }

  .pane-navigator.translucent {
    background: color-mix(in srgb, var(--list) 40%, transparent);
  }

  .pane-navigator.dragging {
    cursor: grabbing;
    user-select: none;
  }

  .nav-track {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: min-content;
  }

  .nav-chip {
    position: relative;
    appearance: none;
    height: 24px;
    max-width: 180px;
    padding: 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    flex-shrink: 0;
    touch-action: none;
    transition:
      background-color var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1)),
      border-color var(--motion-duration, 200ms)
        var(--motion-ease, cubic-bezier(0.2, 0, 0, 1));
  }

  .nav-chip:hover {
    background: var(--selected);
    color: var(--text);
  }

  .nav-chip.visible {
    background: color-mix(in srgb, var(--selected) 72%, transparent);
    color: var(--text);
  }

  .nav-chip.focused {
    border-color: var(--accent);
    color: var(--text);
    font-weight: 600;
  }

  .nav-chip.minimized {
    opacity: 0.65;
  }

  .nav-chip.chip-gap {
    opacity: 0.35;
  }

  .nav-proxy-chip {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 90;
    padding: 0 10px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    pointer-events: none;
    transform-origin: center center;
    will-change: transform;
  }

  .nav-proxy-shadow {
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
    opacity: 0;
    pointer-events: none;
    will-change: opacity;
  }

  .nav-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-dot {
    width: 6px;
    height: 6px;
    flex-shrink: 0;
    border-radius: 50%;
  }

  .dot-unsaved {
    background: var(--accent);
  }

  .dot-changed {
    background: transparent;
    border: 1.5px solid var(--accent);
  }
</style>
