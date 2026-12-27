import mermaid from "mermaid";

const ALLOWED_SVG_TAGS = new Set([
  "svg",
  "g",
  "path",
  "rect",
  "circle",
  "ellipse",
  "line",
  "polyline",
  "polygon",
  "text",
  "tspan",
  "defs",
  "marker",
  "clippath",
  "mask",
  "pattern",
  "lineargradient",
  "radialgradient",
  "stop",
  "title",
  "desc",
  "use",
]);

const UNSAFE_CSS_PATTERN =
  /(@import|expression\s*\(|javascript:|vbscript:|behavior\s*:|\\)/i;
const URL_FUNC_PATTERN = /url\(\s*([^)]*?)\s*\)/gi;

let currentTheme: "dark" | "neutral" | null = null;
let diagramCounter = 0;

type MermaidThemeMode = "system" | "light" | "dark" | "sepia" | "high-contrast";

function resolveIsDark(mode: MermaidThemeMode): boolean {
  if (mode === "dark" || mode === "high-contrast") return true;
  if (mode === "light" || mode === "sepia") return false;
  return (
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );
}

function configureMermaid(themeMode: MermaidThemeMode): void {
  const theme = resolveIsDark(themeMode) ? "dark" : "neutral";
  if (currentTheme === theme) return;
  currentTheme = theme;

  mermaid.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    suppressErrorRendering: true,
    imageLabels: false,
    maxTextSize: 50000,
    maxEdges: 500,
    theme,
  });
}

function isSafeFragmentRef(value: string): boolean {
  const trimmed = value.trim();
  return trimmed.startsWith("#") && !/\s/.test(trimmed);
}

function hasUnsafeUrlFunction(value: string): boolean {
  URL_FUNC_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = URL_FUNC_PATTERN.exec(value)) !== null) {
    const inner = match[1].replace(/^['"]|['"]$/g, "").trim();
    if (!isSafeFragmentRef(inner)) return true;
  }
  return false;
}

function sanitizeSvgTree(rawSvg: string): SVGElement | null {
  const parser = new DOMParser();
  const parsed = parser.parseFromString(rawSvg, "image/svg+xml");
  if (parsed.querySelector("parsererror")) return null;

  const root = parsed.documentElement;
  if (!root || root.tagName.toLowerCase() !== "svg") return null;

  const walk = (el: Element): void => {
    for (const child of Array.from(el.children)) {
      const tag = child.tagName.toLowerCase();
      if (!ALLOWED_SVG_TAGS.has(tag)) {
        child.remove();
        continue;
      }
      walk(child);
    }

    for (const attr of Array.from(el.attributes)) {
      const name = attr.name.toLowerCase();
      const val = attr.value;

      if (name.startsWith("on")) {
        el.removeAttribute(attr.name);
        continue;
      }
      if (name === "href" || name === "xlink:href") {
        if (!isSafeFragmentRef(val)) {
          el.removeAttribute(attr.name);
        }
        continue;
      }
      if (name === "style") {
        if (UNSAFE_CSS_PATTERN.test(val) || hasUnsafeUrlFunction(val)) {
          el.removeAttribute(attr.name);
        }
        continue;
      }
      if (
        (name === "src" || name === "data" || name === "action") ||
        hasUnsafeUrlFunction(val) ||
        /javascript:|vbscript:|data:/i.test(val)
      ) {
        el.removeAttribute(attr.name);
      }
    }
  };

  walk(root);
  return root as unknown as SVGElement;
}

export async function renderMermaidBlocks(
  container: HTMLElement,
  isStale: () => boolean,
  themeMode: MermaidThemeMode = "system",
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

      const sanitizedRoot = sanitizeSvgTree(svg);
      if (!sanitizedRoot) {
        throw new Error("Sanitizer rejected diagram SVG.");
      }

      const wrapper = document.createElement("div");
      wrapper.className = "diagram-block";
      wrapper.setAttribute("role", "img");
      wrapper.setAttribute("aria-label", "Mermaid diagram");
      // Intentionally do not invoke bindFunctions: keeps click directives inert.
      wrapper.appendChild(document.importNode(sanitizedRoot, true));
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
