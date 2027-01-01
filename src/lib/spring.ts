export type Spring = { x: number; v: number };

export const SPRING_LIFT = { response: 0.25, bounce: 0.1 } as const;
export const SPRING_NEIGHBOUR = { response: 0.35, bounce: 0.15 } as const;
export const SPRING_DROP = { response: 0.3, bounce: 0.2 } as const;
export const SPRING_SHEET = { response: 0.35, bounce: 0 } as const;
export const SPRING_FLIGHT = { response: 0.45, bounce: 0.1 } as const;

export const SPRING_STAGGER_MS = 30;
export const DRAG_HYSTERESIS_PX = 8;
const SUBSTEP = 1 / 240;
const MAX_DT = 0.05;
const EPS_X = 0.25;
const EPS_V = 0.5;
const MAX_VELOCITY = 3000;
const VELOCITY_WINDOW_MS = 100;
const VELOCITY_SAMPLES = 4;

/** Tracks recent pointer samples to hand off release velocity (px/s) into a drop spring. */
export class VelocityTracker {
  private samples: Array<{ t: number; x: number; y: number }> = [];

  reset(x: number, y: number, t = performance.now()): void {
    this.samples = [{ t, x, y }];
  }

  push(x: number, y: number, t = performance.now()): void {
    const last = this.samples[this.samples.length - 1];
    if (last && t - last.t < 4) {
      last.x = x;
      last.y = y;
      last.t = t;
      return;
    }
    this.samples.push({ t, x, y });
    if (this.samples.length > VELOCITY_SAMPLES) {
      this.samples.shift();
    }
  }

  velocity(now = performance.now()): { vx: number; vy: number } {
    const cutoff = now - VELOCITY_WINDOW_MS;
    const recent = this.samples.filter((s) => s.t >= cutoff);
    if (recent.length < 2) return { vx: 0, vy: 0 };
    const first = recent[0];
    const last = recent[recent.length - 1];
    const dtSec = (last.t - first.t) / 1000;
    if (dtSec < 0.004) return { vx: 0, vy: 0 };
    const clamp = (v: number) =>
      Math.max(-MAX_VELOCITY, Math.min(MAX_VELOCITY, v));
    return {
      vx: clamp((last.x - first.x) / dtSec),
      vy: clamp((last.y - first.y) / dtSec),
    };
  }
}

/** Critically/under-damped spring integrator with fixed substeps for stable motion. */
export function stepSpring(
  s: Spring,
  target: number,
  response: number,
  bounce: number,
  dt: number,
): void {
  const w = (2 * Math.PI) / response;
  const z = 1 - bounce;
  for (let left = Math.min(Math.max(dt, 0), MAX_DT); left > 0; left -= SUBSTEP) {
    const h = Math.min(SUBSTEP, left);
    s.v += (-w * w * (s.x - target) - 2 * z * w * s.v) * h;
    s.x += s.v * h;
  }
}

export function isSpringSettled(
  s: Spring,
  target: number,
  epsX = EPS_X,
  epsV = EPS_V,
): boolean {
  return Math.abs(s.x - target) <= epsX && Math.abs(s.v) <= epsV;
}

export function snapSpring(s: Spring, target: number): void {
  s.x = target;
  s.v = 0;
}

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined") return false;
  if (document.documentElement?.dataset.reduceMotion === "true") return true;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

// Refresh-rate cap: defaults to 60 Hz (calm, battery-friendly); switchable to 120 Hz.
export type RefreshRateCap = 60 | 120;
let targetMaxHz: RefreshRateCap = 60;

export function setTargetMaxHz(hz: RefreshRateCap): void {
  targetMaxHz = hz === 120 ? 120 : 60;
}

export function getTargetMaxHz(): RefreshRateCap {
  return targetMaxHz;
}

// One shared requestAnimationFrame loop for every spring & drag auto-scroll.
type FrameTask = (dt: number, nowMs: number) => boolean;

const tasks = new Set<FrameTask>();
let rafId: number | null = null;
let lastNow = 0;

function tickAll(nowMs: number): void {
  // 0.5 ms slack prevents exact VSync ticks (16.67 ms / 8.33 ms) from skipping frames.
  const minFrameMs = 1000 / targetMaxHz - 0.5;
  if (lastNow > 0 && nowMs - lastNow < minFrameMs) {
    rafId = requestAnimationFrame(tickAll);
    return;
  }
  const rawDt = lastNow > 0 ? (nowMs - lastNow) / 1000 : 1 / targetMaxHz;
  lastNow = nowMs;
  const dt = Math.min(Math.max(rawDt, 0.001), MAX_DT);

  for (const task of Array.from(tasks)) {
    const keepRunning = task(dt, nowMs);
    if (!keepRunning) {
      tasks.delete(task);
    }
  }

  if (tasks.size > 0) {
    rafId = requestAnimationFrame(tickAll);
  } else {
    rafId = null;
    lastNow = 0;
  }
}

export function scheduleSpringTask(task: FrameTask): () => void {
  tasks.add(task);
  if (rafId === null && typeof requestAnimationFrame === "function") {
    lastNow = 0;
    rafId = requestAnimationFrame(tickAll);
  }
  return () => {
    tasks.delete(task);
    if (tasks.size === 0 && rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
      lastNow = 0;
    }
  };
}
