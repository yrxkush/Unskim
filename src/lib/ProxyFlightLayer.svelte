<script lang="ts" module>
  export interface FlightRect {
    left: number;
    top: number;
    width: number;
    height: number;
  }

  export interface FlightCardSpec {
    id: string;
    title: string;
    subtitle?: string;
    lines?: string[];
    from: FlightRect;
    to: FlightRect;
    delayMs?: number;
    initialOpacity?: number;
    targetOpacity?: number;
  }
</script>

<script lang="ts">
  import { flushSync, onMount } from "svelte";
  import {
    SPRING_FLIGHT,
    isSpringSettled,
    prefersReducedMotion,
    scheduleSpringTask,
    snapSpring,
    stepSpring,
    type Spring,
  } from "$lib/spring";

  interface Props {
    translucent?: boolean;
  }

  let { translucent = false }: Props = $props();

  interface FlightView {
    id: string;
    title: string;
    subtitle: string;
    lines: string[];
    maxW: number;
    maxH: number;
  }

  interface FlightState {
    id: string;
    title: string;
    subtitle: string;
    lines: string[];
    maxW: number;
    maxH: number;
    x: Spring;
    y: Spring;
    w: Spring;
    h: Spring;
    opacity: Spring;
    to: FlightRect;
    targetOpacity: number;
    startAtMs: number;
    landed: boolean;
  }

  let views = $state<FlightView[]>([]);
  const bgEls = new Map<string, HTMLElement>();
  const contentEls = new Map<string, HTMLElement>();
  const flights = new Map<string, FlightState>();
  let stopLoop: (() => void) | null = null;
  let activeGeneration = 0;
  let onCompleteCb: (() => void) | null = null;
  let onCardLandCb: ((id: string) => void) | null = null;

  function attachBg(id: string) {
    return (node: HTMLElement) => {
      bgEls.set(id, node);
      return () => {
        if (bgEls.get(id) === node) bgEls.delete(id);
      };
    };
  }

  function attachContent(id: string) {
    return (node: HTMLElement) => {
      contentEls.set(id, node);
      return () => {
        if (contentEls.get(id) === node) contentEls.delete(id);
      };
    };
  }

  function applyFlightDom(f: FlightState): void {
    const bgEl = bgEls.get(f.id);
    const contentEl = contentEls.get(f.id);
    const curW = Math.max(1, f.w.x);
    const curH = Math.max(1, f.h.x);
    const op = Math.max(0, Math.min(1, f.opacity.x));

    if (bgEl) {
      const sx = curW / f.maxW;
      const sy = curH / f.maxH;
      bgEl.style.transform = `translate3d(${f.x.x.toFixed(2)}px, ${f.y.x.toFixed(2)}px, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
      bgEl.style.opacity = op.toFixed(3);
    }
    if (contentEl) {
      const clipR = Math.max(0, f.maxW - curW);
      const clipB = Math.max(0, f.maxH - curH);
      contentEl.style.transform = `translate3d(${f.x.x.toFixed(2)}px, ${f.y.x.toFixed(2)}px, 0)`;
      contentEl.style.clipPath = `inset(0 ${clipR.toFixed(2)}px ${clipB.toFixed(2)}px 0 round 8px)`;
      contentEl.style.opacity = op.toFixed(3);
    }
  }

  function ensureLoop(): void {
    if (stopLoop) return;
    stopLoop = scheduleSpringTask((dt, nowMs) => {
      if (flights.size === 0) {
        stopLoop = null;
        return false;
      }

      let anyActive = false;
      const landedIds: string[] = [];

      for (const f of flights.values()) {
        if (f.landed) continue;
        if (nowMs < f.startAtMs) {
          applyFlightDom(f);
          anyActive = true;
          continue;
        }

        stepSpring(f.x, f.to.left, SPRING_FLIGHT.response, SPRING_FLIGHT.bounce, dt);
        stepSpring(f.y, f.to.top, SPRING_FLIGHT.response, SPRING_FLIGHT.bounce, dt);
        stepSpring(f.w, f.to.width, SPRING_FLIGHT.response, SPRING_FLIGHT.bounce, dt);
        stepSpring(f.h, f.to.height, SPRING_FLIGHT.response, SPRING_FLIGHT.bounce, dt);
        stepSpring(
          f.opacity,
          f.targetOpacity,
          SPRING_FLIGHT.response,
          0,
          dt,
        );

        const done =
          isSpringSettled(f.x, f.to.left, 0.5, 1.5) &&
          isSpringSettled(f.y, f.to.top, 0.5, 1.5) &&
          isSpringSettled(f.w, f.to.width, 0.5, 1.5) &&
          isSpringSettled(f.h, f.to.height, 0.5, 1.5) &&
          isSpringSettled(f.opacity, f.targetOpacity, 0.02, 0.05);

        if (done) {
          snapSpring(f.x, f.to.left);
          snapSpring(f.y, f.to.top);
          snapSpring(f.w, f.to.width);
          snapSpring(f.h, f.to.height);
          snapSpring(f.opacity, f.targetOpacity);
          f.landed = true;
          landedIds.push(f.id);
        } else {
          anyActive = true;
        }
        applyFlightDom(f);
      }

      const gen = activeGeneration;
      for (const id of landedIds) {
        if (gen !== activeGeneration) return true;
        onCardLandCb?.(id);
      }

      if (!anyActive && gen === activeGeneration) {
        stopLoop = null;
        const doneCb = onCompleteCb;
        onCompleteCb = null;
        onCardLandCb = null;
        flights.clear();
        views = [];
        doneCb?.();
        return false;
      }

      return true;
    });
  }

  export function getCurrentRects(): Map<string, FlightRect> {
    const out = new Map<string, FlightRect>();
    for (const [id, f] of flights) {
      out.set(id, {
        left: f.x.x,
        top: f.y.x,
        width: Math.max(1, f.w.x),
        height: Math.max(1, f.h.x),
      });
    }
    return out;
  }

  export function isRunning(): boolean {
    return flights.size > 0;
  }

  export function cancel(): void {
    activeGeneration += 1;
    if (stopLoop) {
      stopLoop();
      stopLoop = null;
    }
    onCompleteCb = null;
    onCardLandCb = null;
    flights.clear();
    views = [];
  }

  export function launch(
    specs: FlightCardSpec[],
    options?: {
      onComplete?: () => void;
      onCardLand?: (id: string) => void;
      preserveExisting?: boolean;
    },
  ): void {
    if (specs.length === 0) {
      options?.onComplete?.();
      return;
    }

    if (prefersReducedMotion()) {
      cancel();
      for (const spec of specs) {
        options?.onCardLand?.(spec.id);
      }
      options?.onComplete?.();
      return;
    }

    activeGeneration += 1;
    const now = performance.now();
    const keepIds = new Set(specs.map((s) => s.id));
    if (!options?.preserveExisting) {
      for (const existingId of Array.from(flights.keys())) {
        if (!keepIds.has(existingId)) {
          flights.delete(existingId);
        }
      }
    }

    for (const spec of specs) {
      const existing = flights.get(spec.id);
      if (existing) {
        // Redirect from the live position & velocity without jumping!
        existing.maxW = Math.max(existing.maxW, spec.to.width, existing.w.x);
        existing.maxH = Math.max(existing.maxH, spec.to.height, existing.h.x);
        existing.to = spec.to;
        existing.targetOpacity = spec.targetOpacity ?? 1;
        existing.startAtMs = now;
        existing.landed = false;
        existing.title = spec.title;
        existing.subtitle = spec.subtitle ?? "";
        existing.lines = spec.lines ?? [];
      } else {
        const maxW = Math.max(1, spec.from.width, spec.to.width);
        const maxH = Math.max(1, spec.from.height, spec.to.height);
        flights.set(spec.id, {
          id: spec.id,
          title: spec.title,
          subtitle: spec.subtitle ?? "",
          lines: spec.lines ?? [],
          maxW,
          maxH,
          x: { x: spec.from.left, v: 0 },
          y: { x: spec.from.top, v: 0 },
          w: { x: spec.from.width, v: 0 },
          h: { x: spec.from.height, v: 0 },
          opacity: { x: spec.initialOpacity ?? 1, v: 0 },
          to: spec.to,
          targetOpacity: spec.targetOpacity ?? 1,
          startAtMs: now + (spec.delayMs ?? 0),
          landed: false,
        });
      }
    }

    onCompleteCb = options?.onComplete ?? null;
    onCardLandCb = options?.onCardLand ?? null;

    flushSync(() => {
      views = Array.from(flights.values()).map((f) => ({
        id: f.id,
        title: f.title,
        subtitle: f.subtitle,
        lines: f.lines,
        maxW: f.maxW,
        maxH: f.maxH,
      }));
    });

    for (const f of flights.values()) {
      applyFlightDom(f);
    }
    ensureLoop();
  }

  onMount(() => {
    return () => {
      cancel();
    };
  });
</script>

{#if views.length > 0}
  <div class="flight-layer" aria-hidden="true">
    {#each views as card (card.id)}
      <div
        class={["flight-card-bg", { translucent }]}
        style:width={`${card.maxW}px`}
        style:height={`${card.maxH}px`}
        {@attach attachBg(card.id)}
      ></div>
      <div
        class="flight-card-content"
        style:width={`${card.maxW}px`}
        style:height={`${card.maxH}px`}
        {@attach attachContent(card.id)}
      >
        <div class="flight-card-header">
          <span class="flight-card-title">{card.title}</span>
          {#if card.subtitle}
            <span class="flight-card-subtitle">{card.subtitle}</span>
          {/if}
        </div>
        <div class="flight-card-body">
          {#if card.lines.length > 0}
            {#each card.lines as line}
              <p class="flight-card-line">{line}</p>
            {/each}
          {:else}
            <div class="flight-bar bar-long"></div>
            <div class="flight-bar bar-med"></div>
            <div class="flight-bar bar-short"></div>
          {/if}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
  .flight-layer {
    position: fixed;
    inset: 0;
    z-index: 85;
    pointer-events: none;
    contain: layout style;
  }

  .flight-card-bg {
    position: fixed;
    top: 0;
    left: 0;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--reader);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.16);
    transform-origin: top left;
    will-change: transform, opacity;
  }

  .flight-card-bg.translucent {
    background: color-mix(in srgb, var(--reader) 88%, transparent);
  }

  .flight-card-content {
    position: fixed;
    top: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    color: var(--text);
    transform-origin: top left;
    will-change: transform, clip-path, opacity;
  }

  .flight-card-header {
    height: 44px;
    padding: 0 12px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
    overflow: hidden;
  }

  .flight-card-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .flight-card-subtitle {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .flight-card-body {
    flex: 1;
    min-height: 0;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    overflow: hidden;
  }

  .flight-card-line {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .flight-bar {
    height: 10px;
    border-radius: 4px;
    background: var(--selected);
  }

  .flight-bar.bar-long {
    width: 82%;
  }

  .flight-bar.bar-med {
    width: 64%;
  }

  .flight-bar.bar-short {
    width: 46%;
  }
</style>
