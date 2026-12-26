<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, tick } from "svelte";
  import type { RenderedDocument } from "$lib/types";

  const MIN_FONT_SIZE = 13;
  const MAX_FONT_SIZE = 24;
  const DEFAULT_FONT_SIZE = 17;
  const FONT_SIZE_KEY = "doc-font-size";
  const SAFE_DATA_URI = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/;
  const ALLOWED_LINK_SCHEME = /^(https?:\/\/|mailto:)/i;

  let doc = $state<RenderedDocument | null>(null);
  let errorMsg = $state<string | null>(null);
  let loading = $state(false);
  let devMode = $state(false);
  let fontSize = $state(DEFAULT_FONT_SIZE);

  let pendingUrl = $state<string | null>(null);
  let linkError = $state<string | null>(null);
  let lastFocusedLink: HTMLAnchorElement | null = null;
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);
  let docArticleEl = $state<HTMLElement | null>(null);

  let renderToken = 0;

  onMount(() => {
    const saved = localStorage.getItem(FONT_SIZE_KEY);
    if (saved) {
      const parsed = Number.parseInt(saved, 10);
      if (Number.isFinite(parsed)) {
        fontSize = clampFontSize(parsed);
      }
    }

    void invoke<boolean>("is_dev_mode")
      .then((flag) => {
        devMode = flag;
      })
      .catch(() => {
        devMode = false;
      });
  });

  function clampFontSize(size: number): number {
    return Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, size));
  }

  function setFontSize(next: number): void {
    fontSize = clampFontSize(next);
    localStorage.setItem(FONT_SIZE_KEY, String(fontSize));
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function applyDocument(next: RenderedDocument): Promise<void> {
    doc = next;
    errorMsg = null;
    linkError = null;
    pendingUrl = null;
    const token = ++renderToken;

    await tick();
    if (token !== renderToken || next.mode !== "markdown" || !docArticleEl) {
      return;
    }

    const container = docArticleEl;
    const isStale = () => token !== renderToken;

    // Hydrate validated local images as data: URIs (never raw paths or remote URLs).
    if (next.localImages.length > 0) {
      void hydrateLocalImages(container, next.fileId, isStale);
    }

    // Lazy-load syntax highlighting only when the document contains code blocks.
    if (next.hasCodeBlocks) {
      try {
        const { highlightCodeBlocks } = await import("$lib/highlight");
        if (!isStale()) {
          highlightCodeBlocks(container);
        }
      } catch {
        // Leave code blocks readable in plain monospace if highlighting fails.
      }
    }

    // Lazy-load Mermaid (securityLevel: "strict") only when a mermaid block exists.
    if (next.hasMermaid) {
      try {
        const { renderMermaidBlocks } = await import("$lib/mermaid");
        if (!isStale()) {
          await renderMermaidBlocks(container, isStale);
        }
      } catch {
        // Leave escaped diagram source readable if Mermaid fails to load.
      }
    }
  }

  async function hydrateLocalImages(
    container: HTMLElement,
    fileId: number,
    isStale: () => boolean,
  ): Promise<void> {
    const slots = container.querySelectorAll<HTMLElement>(
      "span.local-image-slot[data-local-image]",
    );
    for (const slot of slots) {
      if (isStale()) return;
      const rawId = slot.dataset.localImage;
      if (!rawId) continue;
      const imageId = Number.parseInt(rawId, 10);
      if (!Number.isInteger(imageId) || imageId < 0) continue;

      const alt = slot.textContent ?? "";
      try {
        const dataUri = await invoke<string>("read_local_image", {
          fileId,
          imageId,
        });
        if (isStale()) return;
        if (!SAFE_DATA_URI.test(dataUri)) {
          throw new Error("Blocked unexpected image data.");
        }

        const img = document.createElement("img");
        img.className = "doc-image";
        img.src = dataUri;
        img.alt = alt;
        img.loading = "lazy";
        slot.replaceWith(img);
      } catch {
        if (isStale()) return;
        slot.className = "local-image-missing";
        slot.textContent = alt
          ? `[image unavailable: ${alt}]`
          : "[image unavailable]";
      }
    }
  }

  async function openFile(): Promise<void> {
    if (loading) return;
    loading = true;
    errorMsg = null;
    try {
      const picked = await invoke<RenderedDocument | null>(
        "pick_and_open_markdown",
      );
      if (picked) {
        await applyDocument(picked);
      }
    } catch (err) {
      errorMsg = String(err);
    } finally {
      loading = false;
    }
  }

  async function openEvilFixture(): Promise<void> {
    if (loading) return;
    loading = true;
    errorMsg = null;
    try {
      const fixture = await invoke<RenderedDocument>("open_security_fixture");
      await applyDocument(fixture);
    } catch (err) {
      errorMsg = String(err);
    } finally {
      loading = false;
    }
  }

  function handleDocumentClick(event: MouseEvent): void {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest("a");
    if (!anchor) return;

    event.preventDefault();
    const href = anchor.getAttribute("href")?.trim() ?? "";
    if (!href || !ALLOWED_LINK_SCHEME.test(href)) {
      errorMsg =
        "Link blocked. Only http, https, and mailto links can open outside the app.";
      return;
    }

    lastFocusedLink = anchor;
    linkError = null;
    pendingUrl = href;
    void tick().then(() => cancelBtnEl?.focus());
  }

  function closeLinkModal(): void {
    pendingUrl = null;
    linkError = null;
    lastFocusedLink?.focus();
    lastFocusedLink = null;
  }

  async function confirmOpenLink(): Promise<void> {
    if (!pendingUrl) return;
    const url = pendingUrl;
    try {
      await invoke("open_external_url", { url });
      closeLinkModal();
    } catch (err) {
      linkError = String(err);
    }
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    return (
      tag === "INPUT" ||
      tag === "TEXTAREA" ||
      tag === "SELECT" ||
      target.isContentEditable
    );
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && pendingUrl !== null) {
      event.preventDefault();
      closeLinkModal();
      return;
    }

    if (event.metaKey || event.ctrlKey) {
      const key = event.key;
      if (key === "=" || key === "+") {
        event.preventDefault();
        setFontSize(fontSize + 1);
        return;
      }
      if (key === "-") {
        event.preventDefault();
        setFontSize(fontSize - 1);
        return;
      }
      if (key === "0") {
        event.preventDefault();
        setFontSize(DEFAULT_FONT_SIZE);
        return;
      }
      if (key.toLowerCase() === "o" && !event.shiftKey) {
        event.preventDefault();
        void openFile();
        return;
      }
    }

    if (isEditableTarget(event.target)) {
      return;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="shell">
  <header class="toolbar">
    <div class="toolbar-left">
      <span class="doc-title">{doc ? doc.fileName : "Unskim"}</span>
      {#if doc}
        <span class="meta">{formatBytes(doc.byteLen)}</span>
        {#if doc.mode === "plainText"}
          <span class="meta-badge">Plain text (&gt; 2 MB)</span>
        {/if}
        {#if doc.truncated}
          <span class="meta-badge">Truncated at 4 MB</span>
        {/if}
        {#if doc.blockedRemoteImages > 0}
          <span class="meta-badge">
            {doc.blockedRemoteImages} remote {doc.blockedRemoteImages === 1
              ? "image"
              : "images"} blocked
          </span>
        {/if}
      {/if}
    </div>

    <div class="toolbar-right">
      <div class="font-controls" role="group" aria-label="Text size">
        <button
          type="button"
          class="tool-btn"
          onclick={() => setFontSize(fontSize - 1)}
          disabled={fontSize <= MIN_FONT_SIZE}
          aria-label="Decrease text size"
          title="Decrease text size (Cmd+-)"
        >
          &minus;
        </button>
        <button
          type="button"
          class="tool-btn font-readout"
          onclick={() => setFontSize(DEFAULT_FONT_SIZE)}
          title="Reset text size (Cmd+0)"
        >
          {fontSize}px
        </button>
        <button
          type="button"
          class="tool-btn"
          onclick={() => setFontSize(fontSize + 1)}
          disabled={fontSize >= MAX_FONT_SIZE}
          aria-label="Increase text size"
          title="Increase text size (Cmd+=)"
        >
          +
        </button>
      </div>

      {#if devMode}
        <button
          type="button"
          class="tool-btn"
          onclick={openEvilFixture}
          disabled={loading}
        >
          Load evil.md
        </button>
      {/if}

      <button
        type="button"
        class="tool-btn tool-btn-primary"
        onclick={openFile}
        disabled={loading}
        title="Open Markdown file (Cmd+O)"
      >
        Open file&hellip;
      </button>
    </div>
  </header>

  <main class="canvas">
    {#if errorMsg}
      <div class="banner banner-error" role="alert">
        <span>{errorMsg}</span>
        <button
          type="button"
          class="tool-btn"
          onclick={() => (errorMsg = null)}
        >
          Dismiss
        </button>
      </div>
    {/if}

    {#if !doc}
      <section class="empty-state" aria-label="No file open">
        <p class="empty-heading">Open a Markdown file to read it safely.</p>
        <div class="empty-actions">
          <button
            type="button"
            class="tool-btn tool-btn-primary"
            onclick={openFile}
            disabled={loading}
          >
            Open file&hellip;
          </button>
          {#if devMode}
            <button
              type="button"
              class="tool-btn"
              onclick={openEvilFixture}
              disabled={loading}
            >
              Test fixtures/evil.md
            </button>
          {/if}
        </div>
        <p class="empty-hint">
          <kbd>&#8984;O</kbd> open &middot; <kbd>&#8984;=</kbd> /
          <kbd>&#8984;&minus;</kbd> / <kbd>&#8984;0</kbd> text size
        </p>
      </section>
    {:else if doc.mode === "plainText"}
      <section
        class="plain-view"
        style="--doc-font-size: {fontSize}px"
        aria-label="Plain text document"
      >
        <pre class="plain-text">{doc.plainText}</pre>
      </section>
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <article
        class="doc-body"
        style="--doc-font-size: {fontSize}px"
        bind:this={docArticleEl}
        onclick={handleDocumentClick}
      >
        {#key doc}
          <!-- Sanitized in Rust via comrak (unsafe = false) + ammonia strict allowlist -->
          {@html doc.html}
        {/key}
      </article>
    {/if}
  </main>
</div>

{#if pendingUrl !== null}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) closeLinkModal();
    }}
  >
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="link-dialog-title"
    >
      <h2 id="link-dialog-title" class="modal-title">Open external link?</h2>
      <p class="modal-note">
        This link will open in your default browser outside this app:
      </p>
      <code class="modal-url">{pendingUrl}</code>
      {#if linkError}
        <p class="modal-error" role="alert">{linkError}</p>
      {/if}
      <div class="modal-actions">
        <button
          type="button"
          class="tool-btn"
          bind:this={cancelBtnEl}
          onclick={closeLinkModal}
        >
          Cancel
        </button>
        <button
          type="button"
          class="tool-btn tool-btn-primary"
          onclick={confirmOpenLink}
        >
          Open link
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  :root {
    --bg: #ffffff;
    --sidebar: #f3f4f6;
    --text: #1c1e21;
    --muted: #5f6670;
    --accent: #2456c8;
    --added: #e3f4e5;
    --removed: #fbe5e5;
    --border: #e0e3e7;
    --code-bg: #f6f7f9;
    --syn-keyword: #8a2be2;
    --syn-string: #1a6f3a;
    --syn-comment: #6a737d;
    --syn-number: #9c4a00;
    --syn-title: #1e4ea8;
    --ui-font: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
    --doc-font: Charter, ui-serif, Georgia, serif;
    --mono-font: ui-monospace, Menlo, monospace;
  }

  @media (prefers-color-scheme: dark) {
    :root {
      --bg: #1b1d21;
      --sidebar: #23262b;
      --text: #e6e7e9;
      --muted: #a0a6af;
      --accent: #8ab0ff;
      --added: #1f3a27;
      --removed: #44262a;
      --border: #32363e;
      --code-bg: #23262b;
      --syn-keyword: #c792ea;
      --syn-string: #a3be8c;
      --syn-comment: #858d99;
      --syn-number: #e5a972;
      --syn-title: #8ab0ff;
    }
  }

  :global(*),
  :global(*::before),
  :global(*::after) {
    box-sizing: border-box;
  }

  :global(html),
  :global(body) {
    margin: 0;
    padding: 0;
    background: var(--bg);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.4;
    -webkit-font-smoothing: antialiased;
  }

  :global(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    :global(*),
    :global(*::before),
    :global(*::after) {
      transition: none !important;
      animation: none !important;
    }
  }

  .shell {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    color: var(--text);
  }

  .toolbar {
    position: sticky;
    top: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 40px;
    padding: 6px 14px;
    background: var(--sidebar);
    border-bottom: 1px solid var(--border);
  }

  .toolbar-left,
  .toolbar-right,
  .font-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .toolbar-right {
    flex-shrink: 0;
  }

  .doc-title {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta {
    color: var(--muted);
    white-space: nowrap;
  }

  .meta-badge {
    color: var(--muted);
    border: 1px solid var(--border);
    background: var(--bg);
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 11px;
    white-space: nowrap;
  }

  .tool-btn {
    appearance: none;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.25;
    cursor: pointer;
    white-space: nowrap;
  }

  .tool-btn:hover:not(:disabled) {
    border-color: var(--muted);
  }

  .tool-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .tool-btn-primary {
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 500;
  }

  .font-controls {
    gap: 2px;
  }

  .font-readout {
    min-width: 46px;
    text-align: center;
    color: var(--muted);
  }

  .canvas {
    flex: 1;
    padding: 28px 24px 64px;
  }

  .banner {
    max-width: 72ch;
    margin: 0 auto 20px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 4px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13px;
  }

  .banner-error {
    background: var(--removed);
    color: var(--text);
  }

  .empty-state {
    max-width: 44ch;
    margin: 18vh auto 0;
    text-align: center;
  }

  .empty-heading {
    font-family: var(--doc-font);
    font-size: 19px;
    line-height: 1.45;
    margin: 0 0 18px;
  }

  .empty-actions {
    display: flex;
    justify-content: center;
    gap: 10px;
    margin-bottom: 18px;
  }

  .empty-hint {
    color: var(--muted);
    font-size: 12px;
    margin: 0;
  }

  kbd {
    font-family: var(--mono-font);
    font-size: 11px;
    padding: 1px 4px;
    border: 1px solid var(--border);
    border-radius: 3px;
    background: var(--sidebar);
  }

  .plain-view {
    max-width: 88ch;
    margin: 0 auto;
  }

  .plain-text {
    margin: 0;
    padding: 16px;
    background: var(--code-bg);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-family: var(--mono-font);
    font-size: calc(var(--doc-font-size) * 0.82);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .doc-body {
    max-width: 72ch;
    margin: 0 auto;
    font-family: var(--doc-font);
    font-size: var(--doc-font-size);
    line-height: 1.6;
    overflow-wrap: break-word;
  }

  .doc-body :global(h1),
  .doc-body :global(h2),
  .doc-body :global(h3),
  .doc-body :global(h4),
  .doc-body :global(h5),
  .doc-body :global(h6) {
    font-family: var(--ui-font);
    font-weight: 650;
    line-height: 1.25;
    margin: 1.5em 0 0.5em;
    letter-spacing: -0.01em;
  }

  .doc-body :global(h1) {
    font-size: 1.75em;
    margin-top: 0.25em;
    padding-bottom: 0.25em;
    border-bottom: 1px solid var(--border);
  }

  .doc-body :global(h2) {
    font-size: 1.35em;
  }

  .doc-body :global(h3) {
    font-size: 1.15em;
  }

  .doc-body :global(p),
  .doc-body :global(ul),
  .doc-body :global(ol),
  .doc-body :global(blockquote),
  .doc-body :global(pre),
  .doc-body :global(table) {
    margin: 0 0 1em;
  }

  .doc-body :global(a) {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .doc-body :global(blockquote) {
    margin-left: 0;
    padding-left: 1em;
    border-left: 3px solid var(--border);
    color: var(--muted);
  }

  .doc-body :global(code) {
    font-family: var(--mono-font);
    font-size: 0.85em;
    background: var(--code-bg);
    padding: 0.1em 0.35em;
    border-radius: 3px;
  }

  .doc-body :global(pre) {
    background: var(--code-bg);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 12px 14px;
    overflow-x: auto;
    line-height: 1.45;
  }

  .doc-body :global(pre code) {
    background: transparent;
    padding: 0;
    font-size: 0.84em;
  }

  .doc-body :global(table) {
    width: 100%;
    border-collapse: collapse;
    font-family: var(--ui-font);
    font-size: 0.86em;
  }

  .doc-body :global(th),
  .doc-body :global(td) {
    text-align: left;
    padding: 6px 10px;
    border: 1px solid var(--border);
  }

  .doc-body :global(th) {
    background: var(--sidebar);
    font-weight: 600;
  }

  .doc-body :global(hr) {
    border: 0;
    border-top: 1px solid var(--border);
    margin: 1.75em 0;
  }

  .doc-body :global(input[type="checkbox"]) {
    margin-right: 0.45em;
    vertical-align: middle;
  }

  .doc-body :global(.doc-image) {
    display: block;
    max-width: 100%;
    height: auto;
    margin: 1em 0;
    border: 1px solid var(--border);
    border-radius: 4px;
  }

  .doc-body :global(.local-image-slot),
  .doc-body :global(.local-image-missing) {
    color: var(--muted);
    font-family: var(--mono-font);
    font-size: 0.82em;
  }

  .doc-body :global(.diagram-block) {
    margin: 1em 0;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg);
    overflow-x: auto;
  }

  .doc-body :global(.diagram-error) {
    margin: 1em 0;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--removed);
  }

  .doc-body :global(.diagram-error-note) {
    font-family: var(--ui-font);
    font-size: 12px;
    margin: 0 0 8px;
  }

  .doc-body :global(.diagram-error pre) {
    margin: 0;
  }

  /* Minimal highlight.js token styling using app tokens */
  .doc-body :global(.hljs-keyword),
  .doc-body :global(.hljs-selector-tag),
  .doc-body :global(.hljs-literal) {
    color: var(--syn-keyword);
  }

  .doc-body :global(.hljs-string),
  .doc-body :global(.hljs-attr),
  .doc-body :global(.hljs-regexp) {
    color: var(--syn-string);
  }

  .doc-body :global(.hljs-comment),
  .doc-body :global(.hljs-quote) {
    color: var(--syn-comment);
    font-style: italic;
  }

  .doc-body :global(.hljs-number),
  .doc-body :global(.hljs-symbol),
  .doc-body :global(.hljs-built_in) {
    color: var(--syn-number);
  }

  .doc-body :global(.hljs-title),
  .doc-body :global(.hljs-section),
  .doc-body :global(.hljs-type) {
    color: var(--syn-title);
  }

  .doc-body :global(.hljs-addition) {
    background: var(--added);
  }

  .doc-body :global(.hljs-deletion) {
    background: var(--removed);
  }

  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: rgba(0, 0, 0, 0.35);
  }

  .modal {
    width: 100%;
    max-width: 520px;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 18px 20px;
  }

  .modal-title {
    margin: 0 0 8px;
    font-size: 15px;
    font-weight: 650;
  }

  .modal-note {
    margin: 0 0 10px;
    color: var(--muted);
    font-size: 13px;
  }

  .modal-url {
    display: block;
    padding: 10px;
    background: var(--code-bg);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-family: var(--mono-font);
    font-size: 12px;
    line-height: 1.45;
    word-break: break-all;
    user-select: all;
    margin-bottom: 14px;
  }

  .modal-error {
    margin: 0 0 12px;
    padding: 8px 10px;
    background: var(--removed);
    border-radius: 4px;
    font-size: 12px;
  }

  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  @media (max-width: 720px) {
    .toolbar {
      flex-wrap: wrap;
    }

    .canvas {
      padding: 20px 16px 48px;
    }
  }
</style>
