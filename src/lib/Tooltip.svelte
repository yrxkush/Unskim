<script lang="ts">
  import { onMount, tick } from "svelte";

  const SHOW_DELAY_MS = 400;
  const EDGE_MARGIN = 8;
  const OFFSET_Y = 6;

  let visible = $state(false);
  let text = $state("");
  let left = $state(0);
  let top = $state(0);
  let tooltipEl = $state<HTMLDivElement | null>(null);

  let timer: ReturnType<typeof setTimeout> | null = null;
  let activeTarget: HTMLElement | null = null;
  let hideQueued = false;

  function clearTimer(): void {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function hide(): void {
    clearTimer();
    activeTarget = null;
    if (!visible || hideQueued) return;
    // Defer hiding out of synchronous focusout/blur events fired while Svelte reorders DOM nodes.
    hideQueued = true;
    queueMicrotask(() => {
      hideQueued = false;
      if (activeTarget === null) {
        visible = false;
      }
    });
  }

  async function showFor(el: HTMLElement): Promise<void> {
    const label = el.getAttribute("aria-label")?.trim();
    if (!label) return;
    if (!el.isConnected) return;

    activeTarget = el;
    text = label;
    visible = true;
    await tick();
    if (!visible || activeTarget !== el || !tooltipEl) return;

    const anchorRect = el.getBoundingClientRect();
    const tipRect = tooltipEl.getBoundingClientRect();

    const maxLeft = Math.max(EDGE_MARGIN, window.innerWidth - tipRect.width - EDGE_MARGIN);
    const centeredLeft = anchorRect.left + anchorRect.width / 2 - tipRect.width / 2;
    left = Math.min(maxLeft, Math.max(EDGE_MARGIN, centeredLeft));

    let nextTop = anchorRect.bottom + OFFSET_Y;
    if (nextTop + tipRect.height + EDGE_MARGIN > window.innerHeight) {
      nextTop = anchorRect.top - tipRect.height - OFFSET_Y;
    }
    const maxTop = Math.max(EDGE_MARGIN, window.innerHeight - tipRect.height - EDGE_MARGIN);
    top = Math.min(maxTop, Math.max(EDGE_MARGIN, nextTop));
  }

  function scheduleFor(target: EventTarget | null, immediateOnFocus: boolean): void {
    if (!(target instanceof Element)) return;
    const el = target.closest<HTMLElement>("[data-tooltip]");
    if (!el || el.hasAttribute("disabled")) {
      hide();
      return;
    }
    if (activeTarget === el && (visible || timer !== null)) return;
    clearTimer();
    activeTarget = el;
    const delay = immediateOnFocus ? 0 : SHOW_DELAY_MS;
    if (delay === 0) {
      void showFor(el);
    } else {
      timer = setTimeout(() => {
        timer = null;
        void showFor(el);
      }, delay);
    }
  }

  onMount(() => {
    const onPointerOver = (e: PointerEvent) => {
      scheduleFor(e.target, false);
    };
    const onPointerOut = (e: PointerEvent) => {
      if (!activeTarget) return;
      const related = e.relatedTarget;
      if (related instanceof Element && activeTarget.contains(related)) return;
      hide();
    };
    const onFocusIn = (e: FocusEvent) => {
      if (e.target instanceof Element && !e.target.matches(":focus-visible")) {
        return;
      }
      scheduleFor(e.target, true);
    };
    const onFocusOut = () => hide();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") hide();
    };
    const onPointerDown = () => hide();
    const onScroll = () => hide();
    const onResize = () => hide();

    document.addEventListener("pointerover", onPointerOver, true);
    document.addEventListener("pointerout", onPointerOut, true);
    document.addEventListener("focusin", onFocusIn, true);
    document.addEventListener("focusout", onFocusOut, true);
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onResize);

    return () => {
      clearTimer();
      document.removeEventListener("pointerover", onPointerOver, true);
      document.removeEventListener("pointerout", onPointerOut, true);
      document.removeEventListener("focusin", onFocusIn, true);
      document.removeEventListener("focusout", onFocusOut, true);
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
    };
  });
</script>

{#if visible && text}
  <div
    bind:this={tooltipEl}
    class="shared-tooltip"
    role="tooltip"
    style:left={`${Math.round(left)}px`}
    style:top={`${Math.round(top)}px`}
  >
    {text}
  </div>
{/if}

<style>
  .shared-tooltip {
    position: fixed;
    z-index: 90;
    pointer-events: none;
    background: var(--reader);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 4px 8px;
    font-family: var(--ui-font);
    font-size: 12px;
    line-height: 1.3;
    white-space: nowrap;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.14);
  }
</style>
