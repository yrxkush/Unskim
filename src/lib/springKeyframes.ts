import { getTargetMaxHz, stepSpring, type Spring } from "./spring";

export const SPRING_KEYFRAME_DURATION_MS = 420;

export interface SpringKeyframeRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Precomputes spring progress values `0 -> 1` using the app's exact `stepSpring` integrator.
 * Passed to `element.animate()` so settle animations run off the JS frame loop.
 */
export function sampleSpringProgress(
  durationMs = SPRING_KEYFRAME_DURATION_MS,
  response = 0.34,
  bounce = 0.12,
  steps = 28,
): number[] {
  const s: Spring = { x: 0, v: 0 };
  const dt = durationMs / 1000 / steps;
  const out: number[] = [0];
  for (let i = 1; i < steps; i++) {
    stepSpring(s, 1, response, bounce, dt);
    out.push(s.x);
  }
  out.push(1);
  return out;
}

/**
 * Builds `element.animate()` keyframes using ONLY `transform` and `clip-path`.
 * Element box stays fixed at `(maxW, maxH)` so text is never scaled.
 */
export function buildRectFlightKeyframes(
  from: SpringKeyframeRect,
  to: SpringKeyframeRect,
  opts?: {
    durationMs?: number;
    response?: number;
    bounce?: number;
    radiusPx?: number;
  },
): Keyframe[] {
  const durationMs = opts?.durationMs ?? SPRING_KEYFRAME_DURATION_MS;
  const response = opts?.response ?? 0.34;
  const bounce = opts?.bounce ?? 0.12;
  const radius = opts?.radiusPx ?? 8;
  const maxW = Math.max(1, from.width, to.width);
  const maxH = Math.max(1, from.height, to.height);
  const defaultSteps = Math.min(
    60,
    Math.max(20, Math.ceil((durationMs / 1000) * getTargetMaxHz())),
  );
  const progress = sampleSpringProgress(durationMs, response, bounce, defaultSteps);

  return progress.map((t, idx) => {
    const x = from.left + (to.left - from.left) * t;
    const y = from.top + (to.top - from.top) * t;
    const w = Math.max(1, from.width + (to.width - from.width) * t);
    const h = Math.max(1, from.height + (to.height - from.height) * t);
    const clipR = Math.max(0, maxW - w);
    const clipB = Math.max(0, maxH - h);
    return {
      offset: idx / (progress.length - 1),
      transform: `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0)`,
      clipPath: `inset(0 ${clipR.toFixed(2)}px ${clipB.toFixed(2)}px 0 round ${radius}px)`,
    };
  });
}

/**
 * Builds `element.animate()` keyframes for a pure `translate3d` spring settle (e.g. drag drop).
 */
export function buildTranslateSpringKeyframes(
  fromX: number,
  fromY: number,
  toX: number,
  toY: number,
  opts?: {
    fromScale?: number;
    toScale?: number;
    durationMs?: number;
    response?: number;
    bounce?: number;
  },
): Keyframe[] {
  const durationMs = opts?.durationMs ?? 320;
  const response = opts?.response ?? 0.3;
  const bounce = opts?.bounce ?? 0.2;
  const fromScale = opts?.fromScale ?? 1;
  const toScale = opts?.toScale ?? 1;
  const defaultSteps = Math.min(
    52,
    Math.max(18, Math.ceil((durationMs / 1000) * getTargetMaxHz())),
  );
  const progress = sampleSpringProgress(durationMs, response, bounce, defaultSteps);

  return progress.map((t, idx) => {
    const x = fromX + (toX - fromX) * t;
    const y = fromY + (toY - fromY) * t;
    const sc = fromScale + (toScale - fromScale) * t;
    return {
      offset: idx / (progress.length - 1),
      transform: `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) scale(${sc.toFixed(4)})`,
    };
  });
}
