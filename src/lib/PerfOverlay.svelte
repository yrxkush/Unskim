<script lang="ts">
  import { onMount } from "svelte";

  interface Props {
    visible: boolean;
    drawerState?: string;
    drawerLastEvent?: string;
  }

  let {
    visible,
    drawerState = "hidden",
    drawerLastEvent = "init",
  }: Props = $props();

  let lastMs = $state(0);
  let avgMs = $state(0);
  let p95Ms = $state(0);
  let maxMs = $state(0);
  let totalFrames = $state(0);
  let over16Frames = $state(0);
  let over20Frames = $state(0);

  let samples: number[] = [];
  let rafId: number | null = null;
  let lastTs = 0;

  function recompute(): void {
    const n = samples.length;
    totalFrames = n;
    if (n === 0) {
      lastMs = 0;
      avgMs = 0;
      p95Ms = 0;
      maxMs = 0;
      over16Frames = 0;
      over20Frames = 0;
      return;
    }
    let sum = 0;
    let mx = 0;
    let o16 = 0;
    let o20 = 0;
    for (let i = 0; i < n; i++) {
      const v = samples[i];
      sum += v;
      if (v > mx) mx = v;
      if (v > 16.7) o16++;
      if (v > 20) o20++;
    }
    const sorted = [...samples].sort((a, b) => a - b);
    const p95Idx = Math.min(n - 1, Math.floor(n * 0.95));
    lastMs = samples[n - 1];
    avgMs = sum / n;
    p95Ms = sorted[p95Idx];
    maxMs = mx;
    over16Frames = o16;
    over20Frames = o20;
  }

  function reset(): void {
    samples = [];
    lastTs = 0;
    recompute();
  }

  function stopLoop(): void {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    lastTs = 0;
  }

  function startLoop(): void {
    if (rafId !== null) return;
    let uiTick = 0;
    const step = (ts: number) => {
      if (lastTs > 0) {
        const dt = ts - lastTs;
        // Ignore long background/tab-switch pauses (> 250ms) only if huge? Keep real drops up to 1s.
        if (dt > 0 && dt < 1000) {
          samples.push(dt);
          if (samples.length > 600) {
            samples.shift();
          }
          // Update DOM readout every 4 frames so the overlay itself stays near-zero cost.
          uiTick++;
          if (uiTick >= 4) {
            uiTick = 0;
            recompute();
          }
        }
      }
      lastTs = ts;
      rafId = requestAnimationFrame(step);
    };
    rafId = requestAnimationFrame(step);
  }

  $effect(() => {
    if (visible) startLoop();
    else stopLoop();
  });

  onMount(() => {
    return () => stopLoop();
  });
</script>

{#if visible}
  <aside class="perf-overlay" aria-label="Frame timing overlay">
    <div class="perf-header">
      <span class="perf-title">Frames (60Hz target 16.7ms)</span>
      <button type="button" class="perf-reset" onclick={reset}>Reset</button>
    </div>
    <div class="perf-grid">
      <span class="perf-label">last</span>
      <span class={["perf-val", { warn: lastMs > 16.7, bad: lastMs > 20 }]}>
        {lastMs.toFixed(1)} ms
      </span>
      <span class="perf-label">avg</span>
      <span class={["perf-val", { warn: avgMs > 16.7, bad: avgMs > 20 }]}>
        {avgMs.toFixed(1)} ms
      </span>
      <span class="perf-label">p95</span>
      <span class={["perf-val", { warn: p95Ms > 16.7, bad: p95Ms > 20 }]}>
        {p95Ms.toFixed(1)} ms
      </span>
      <span class="perf-label">max</span>
      <span class={["perf-val", { warn: maxMs > 16.7, bad: maxMs > 20 }]}>
        {maxMs.toFixed(1)} ms
      </span>
      <span class="perf-label">&gt;16.7ms</span>
      <span class={["perf-val", { warn: over16Frames > 0 }]}>
        {over16Frames} / {totalFrames}
      </span>
      <span class="perf-label">&gt;20ms</span>
      <span class={["perf-val", { bad: over20Frames > 0 }]}>
        {over20Frames} / {totalFrames}
      </span>
      <span class="perf-label">drawer</span>
      <span class="perf-val">{drawerState}</span>
      <span class="perf-label">event</span>
      <span class="perf-val perf-event">{drawerLastEvent}</span>
    </div>
  </aside>
{/if}

<style>
  .perf-overlay {
    position: fixed;
    top: 60px;
    right: 12px;
    z-index: 99;
    width: 210px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--list);
    color: var(--text);
    font-family: var(--mono-font);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    line-height: 1.45;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.18);
    contain: layout paint style;
  }

  .perf-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 6px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--line);
  }

  .perf-title {
    font-weight: 600;
    color: var(--muted);
    font-size: 10px;
  }

  .perf-reset {
    appearance: none;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: var(--reader);
    color: var(--text);
    font-family: var(--mono-font);
    font-size: 10px;
    padding: 1px 6px;
    cursor: pointer;
  }

  .perf-reset:hover {
    background: var(--selected);
  }

  .perf-grid {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 2px 10px;
  }

  .perf-label {
    color: var(--muted);
  }

  .perf-val {
    text-align: right;
    color: var(--text);
  }

  .perf-val.warn {
    color: #c2820a;
  }

  .perf-val.bad {
    color: #d13438;
    font-weight: 600;
  }

  .perf-event {
    max-width: 130px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
