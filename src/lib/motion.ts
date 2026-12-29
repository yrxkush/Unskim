export const MOTION_DURATION_MS = 200;
export const MOTION_EASING_CSS = "cubic-bezier(0.2, 0, 0, 1)";

/** Evaluates CSS `cubic-bezier(0.2, 0, 0, 1)` for Svelte transitions and `animate:flip`. */
export function motionEase(t: number): number {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  // Solve x(u) = t for P1=(0.2, 0), P2=(0, 1) with monotonic bisection.
  let lo = 0;
  let hi = 1;
  let u = t;
  for (let i = 0; i < 12; i++) {
    u = (lo + hi) * 0.5;
    const inv = 1 - u;
    const x = 0.6 * inv * inv * u + u * u * u;
    if (x < t) lo = u;
    else hi = u;
  }
  const inv = 1 - u;
  return 3 * inv * u * u + u * u * u;
}

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined") return false;
  if (document.documentElement?.dataset.reduceMotion === "true") return true;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function motionDuration(): number {
  return prefersReducedMotion() ? 0 : MOTION_DURATION_MS;
}

export function playDropSettle(
  el: HTMLElement | undefined,
  fromTransform: string,
): void {
  if (
    !el ||
    prefersReducedMotion() ||
    !fromTransform ||
    fromTransform === "none" ||
    typeof el.animate !== "function"
  ) {
    return;
  }
  el.animate(
    [
      { transform: fromTransform },
      { transform: "translate3d(0px, 0px, 0px) scale(1)" },
    ],
    {
      duration: MOTION_DURATION_MS,
      easing: MOTION_EASING_CSS,
    },
  );
}
