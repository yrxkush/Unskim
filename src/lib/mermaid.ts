import mermaid from "mermaid";

let currentTheme: "dark" | "neutral" | null = null;
let diagramCounter = 0;

function resolveIsDark(mode: "system" | "light" | "dark"): boolean {
  if (mode === "dark") return true;
  if (mode === "light") return false;
  return (
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );
}

function configureMermaid(themeMode: "system" | "light" | "dark"): void {
  const theme = resolveIsDark(themeMode) ? "dark" : "neutral";
  if (currentTheme === theme) return;
  currentTheme = theme;

  mermaid.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    theme,
  });
}

export async function renderMermaidBlocks(
  container: HTMLElement,
  isStale: () => boolean,
  themeMode: "system" | "light" | "dark" = "system",
): Promise<void> {
  const blocks = container.querySelectorAll<HTMLElement>(
    "pre > code.language-mermaid",
  );
  if (blocks.length === 0) return;

  configureMermaid(themeMode);

  for (const codeEl of blocks) {
    if (isStale()) return;
    const pre = codeEl.parentElement;
    if (!pre) continue;

    const source = codeEl.textContent ?? "";
    const renderId = `diagram-${Date.now()}-${diagramCounter++}`;

    try {
      const { svg } = await mermaid.render(renderId, source);
      if (isStale()) return;

      const wrapper = document.createElement("div");
      wrapper.className = "diagram-block";
      wrapper.setAttribute("role", "img");
      wrapper.setAttribute("aria-label", "Mermaid diagram");
      // Intentionally do not invoke bindFunctions: keeps click directives inert.
      wrapper.innerHTML = svg;
      pre.replaceWith(wrapper);
    } catch {
      document.getElementById(`d${renderId}`)?.remove();
      if (isStale()) return;

      const fallback = document.createElement("div");
      fallback.className = "diagram-error";

      const note = document.createElement("p");
      note.className = "diagram-error-note";
      note.textContent = "Could not render diagram. Showing source text.";

      const codePre = document.createElement("pre");
      const code = document.createElement("code");
      code.textContent = source;
      codePre.appendChild(code);

      fallback.appendChild(note);
      fallback.appendChild(codePre);
      pre.replaceWith(fallback);
    }
  }
}
