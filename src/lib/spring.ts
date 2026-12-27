export type Spring = { x: number; v: number };

export const SPRING_LIFT = { response: 0.25, bounce: 0.1 } as const;
export const SPRING_NEIGHBOUR = { response: 0.35, bounce: 0.15 } as const;
export const SPRING_DROP = { response: 0.3, bounce: 0.2 } as const;
export const SPRING_SHEET = { response: 0.35, bounce: 0 } as const;
export const SPRING_FLIGHT = { response: 0.45, bounce: 0.1 } as const;

export const SPRING_STAGGER_MS = 30;
const SUBSTEP = 1 / 240;
const MAX_DT = 0.05;
const EPS_X = 0.25;
const EPS_V = 0.5;

/** Critically/under-damped spring integrator matching docs/motion-spec.md Rule 3. */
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
  return (
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

// One shared requestAnimationFrame loop for every spring & drag auto-scroll.
type FrameTask = (dt: number, nowMs: number) => boolean;

const tasks = new Set<FrameTask>();
let rafId: number | null = null;
let lastNow = 0;

function tickAll(nowMs: number): void {
  const rawDt = lastNow > 0 ? (nowMs - lastNow) / 1000 : 1 / 60;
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
