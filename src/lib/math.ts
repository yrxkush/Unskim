import katex from "katex";
import "katex/dist/katex.min.css";

const KATEX_OPTS = {
  throwOnError: false,
  strict: false,
  trust: false,
  maxExpand: 500,
  maxSize: 20,
} as const;

export function renderMathElements(
  container: HTMLElement,
  isStale: () => boolean,
): void {
  const inlineSlots = container.querySelectorAll<HTMLElement>(
    "span.math-slot[data-math-display]",
  );
  for (const slot of inlineSlots) {
    if (isStale()) return;
    if (slot.dataset.mathRendered === "1") continue;
    const tex = slot.textContent ?? "";
    const displayMode = slot.dataset.mathDisplay === "block";
    const target = document.createElement(displayMode ? "div" : "span");
    target.className = displayMode ? "math-block" : "math-inline";
    try {
      katex.render(tex, target, { ...KATEX_OPTS, displayMode });
      slot.dataset.mathRendered = "1";
      slot.replaceChildren(target);
    } catch {
      slot.dataset.mathRendered = "1";
    }
  }

  const codeBlocks = container.querySelectorAll<HTMLElement>(
    "pre > code.language-math",
  );
  for (const codeEl of codeBlocks) {
    if (isStale()) return;
    const pre = codeEl.parentElement;
    if (!pre) continue;
    const tex = codeEl.textContent ?? "";
    const wrapper = document.createElement("div");
    wrapper.className = "math-block";
    try {
      katex.render(tex, wrapper, { ...KATEX_OPTS, displayMode: true });
      pre.replaceWith(wrapper);
    } catch {
      // Leave escaped source block visible if KaTeX fails.
    }
  }
}
