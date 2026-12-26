<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import type {
    FileEventPayload,
    PendingStartup,
    ReloadResult,
    RenderedDocument,
  } from "$lib/types";

  const MIN_FONT_SIZE = 13;
  const MAX_FONT_SIZE = 24;
  const DEFAULT_FONT_SIZE = 17;
  const FONT_SIZE_KEY = "doc-font-size";
  const SAFE_DATA_URI = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/;
  const ALLOWED_LINK_SCHEME = /^(https?:\/\/|mailto:)/i;

  let doc = $state<RenderedDocument | null>(null);
  let errorMsg = $state<string | null>(null);
  let fileMissing = $state(false);
  let loading = $state(false);
  let dragActive = $state(false);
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

    const unlisteners: UnlistenFn[] = [];
    let disposed = false;

    void (async () => {
      try {
        devMode = await invoke<boolean>("is_dev_mode");
      } catch {
        devMode = false;
      }

      // Attach listeners before draining cold-start queue so no warm event can slip through.
      const listeners = await Promise.all([
        listen<FileEventPayload>("file-opened", (event) => {
          void openByFileId(event.payload.fileId);
        }),
        listen<string>("open-error", (event) => {
          errorMsg = event.payload;
        }),
        listen<FileEventPayload>("file-changed", (event) => {
          if (doc && doc.fileId === event.payload.fileId) {
            void reloadFile(event.payload.fileId, true);
          }
        }),
        listen<boolean>("drag-state", (event) => {
          dragActive = event.payload;
        }),
      ]);

      if (disposed) {
        for (const unlisten of listeners) unlisten();
        return;
      }
      unlisteners.push(...listeners);

      try {
        const startup = await invoke<PendingStartup>("take_pending_opens");
        if (startup.errors.length > 0) {
          errorMsg = startup.errors[startup.errors.length - 1];
        }
        if (startup.fileIds.length > 0) {
          await openByFileId(startup.fileIds[startup.fileIds.length - 1]);
        }
      } catch (err) {
        errorMsg = String(err);
      }
    })();

    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
    };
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

  async function applyDocument(
    next: RenderedDocument,
    preserveScroll: boolean,
  ): Promise<void> {
    const savedScroll = preserveScroll ? window.scrollY : 0;

    doc = next;
    errorMsg = null;
    fileMissing = false;
    linkError = null;
    pendingUrl = null;
    const token = ++renderToken;

    await tick();
    if (token !== renderToken || next.mode !== "markdown" || !docArticleEl) {
      if (preserveScroll) restoreScroll(savedScroll);
      return;
    }

    const container = docArticleEl;
    const isStale = () => token !== renderToken;

    const tasks: Promise<void>[] = [];

    if (next.localImages.length > 0) {
      tasks.push(hydrateLocalImages(container, next.fileId, isStale));
    }

    if (next.hasCodeBlocks) {
      tasks.push(
        import("$lib/highlight")
          .then(({ highlightCodeBlocks }) => {
            if (!isStale()) highlightCodeBlocks(container);
          })
          .catch(() => {
            // Keep code blocks readable in plain monospace.
          }),
      );
    }

    if (next.hasMermaid) {
      tasks.push(
        import("$lib/mermaid")
          .then(({ renderMermaidBlocks }) =>
            !isStale() ? renderMermaidBlocks(container, isStale) : undefined,
          )
          .catch(() => {
            // Keep escaped diagram source readable.
          }),
      );
    }

    if (preserveScroll) {
      restoreScroll(savedScroll);
      await Promise.all(tasks);
      if (!isStale()) restoreScroll(savedScroll);
    }
  }

  function restoreScroll(targetY: number): void {
    const maxScroll = Math.max(
      0,
      document.documentElement.scrollHeight - window.innerHeight,
    );
    window.scrollTo({ top: Math.min(targetY, maxScroll), behavior: "instant" });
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

  async function openByFileId(fileId: number): Promise<void> {
    loading = true;
    errorMsg = null;
    try {
      const next = await invoke<RenderedDocument>("get_document", { fileId });
      await applyDocument(next, false);
    } catch (err) {
      errorMsg = String(err);
    } finally {
      loading = false;
    }
  }

  async function reloadFile(
    fileId: number,
    preserveScroll: boolean,
  ): Promise<void> {
    try {
      const result = await invoke<ReloadResult>("reload_document", { fileId });
      if (result.status === "missing") {
        fileMissing = true;
      } else if (result.status === "updated") {
        await applyDocument(result.document, preserveScroll);
      } else if (result.status === "unchanged" && fileMissing) {
        fileMissing = false;
      }
    } catch (err) {
      errorMsg = String(err);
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
        await applyDocument(picked, false);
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
      await applyDocument(fixture, false);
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
      if (key.toLowerCase() === "r" && !event.shiftKey && doc) {
        event.preventDefault();
        void reloadFile(doc.fileId, true);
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
  <header class="toolbar" data-tauri-drag-region>
    <div class="toolbar-left" data-tauri-drag-region>
      <span class="doc-title" data-tauri-drag-region>
        {doc ? doc.fileName : "Unskim"}
      </span>
      {#if doc}
        <span class="meta" data-tauri-drag-region>{formatBytes(doc.byteLen)}</span>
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

    {#if fileMissing && doc}
      <div class="banner banner-warning" role="status">
        <span>File moved or deleted. Open it again or drop a Markdown file here.</span>
        <button type="button" class="tool-btn" onclick={openFile}>
          Open file&hellip;
        </button>
      </div>
    {/if}

    {#if !doc}
      <section class="empty-state glass-sheet" aria-label="No file open">
        <p class="empty-heading">Open or drop a Markdown file to read it safely.</p>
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
          <kbd>&#8984;O</kbd> open &middot; <kbd>&#8984;R</kbd> reload &middot;
          <kbd>&#8984;=</kbd> / <kbd>&#8984;&minus;</kbd> / <kbd>&#8984;0</kbd> text size
        </p>
      </section>
    {:else if doc.mode === "plainText"}
      <section
        class="plain-view glass-sheet"
        style="--doc-font-size: {fontSize}px"
        aria-label="Plain text document"
      >
        <pre class="plain-text">{doc.plainText}</pre>
      </section>
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <article
        class="doc-body glass-sheet"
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

{#if dragActive}
  <div class="drop-overlay" aria-live="polite">
    <div class="drop-card">
      <p class="drop-title">Drop Markdown file to open</p>
      <p class="drop-hint">.md, .markdown, or .mdx</p>
    </div>
  </div>
{/if}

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
    /* Core semantic tokens */
    --bg: #ffffff;
    --sidebar: #f3f4f6;
    --text: #1c1e21;
    --muted: #525963;
    --accent: #2456c8;
    --added: rgba(227, 244, 229, 0.78);
    --removed: rgba(251, 229, 229, 0.78);

    /* Dynamic glass morphism surfaces layered over native macOS Liquid Glass */
    --glass-canvas: rgba(248, 250, 252, 0.24);
    --glass-toolbar: rgba(248, 249, 252, 0.44);
    --glass-sheet: rgba(255, 255, 255, 0.54);
    --glass-control: rgba(255, 255, 255, 0.52);
    --glass-control-hover: rgba(255, 255, 255, 0.74);
    --glass-surface: rgba(243, 245, 249, 0.58);
    --glass-modal: rgba(252, 253, 255, 0.76);
    --glass-border: rgba(28, 30, 33, 0.11);
    --glass-highlight: rgba(255, 255, 255, 0.72);
    --glass-shadow: 0 8px 32px rgba(15, 23, 42, 0.08);
    --warning-bg: rgba(255, 244, 214, 0.72);
    --backdrop-scrim: rgba(15, 23, 42, 0.22);

    --syn-keyword: #7c2ae8;
    --syn-string: #1a6f3a;
    --syn-comment: #5c6570;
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
      --text: #eef0f3;
      --muted: #b0b6c0;
      --accent: #8ab0ff;
      --added: rgba(31, 58, 39, 0.72);
      --removed: rgba(68, 38, 42, 0.74);

      --glass-canvas: rgba(18, 20, 26, 0.26);
      --glass-toolbar: rgba(26, 29, 36, 0.44);
      --glass-sheet: rgba(25, 28, 34, 0.54);
      --glass-control: rgba(255, 255, 255, 0.08);
      --glass-control-hover: rgba(255, 255, 255, 0.15);
      --glass-surface: rgba(255, 255, 255, 0.06);
      --glass-modal: rgba(28, 31, 38, 0.78);
      --glass-border: rgba(255, 255, 255, 0.13);
      --glass-highlight: rgba(255, 255, 255, 0.14);
      --glass-shadow: 0 12px 36px rgba(0, 0, 0, 0.32);
      --warning-bg: rgba(94, 68, 20, 0.62);
      --backdrop-scrim: rgba(0, 0, 0, 0.42);

      --syn-keyword: #c792ea;
      --syn-string: #a3be8c;
      --syn-comment: #959da8;
      --syn-number: #e5a972;
      --syn-title: #8ab0ff;
    }
  }

  @media (prefers-reduced-transparency: reduce) {
    :root {
      --glass-canvas: var(--bg);
      --glass-toolbar: var(--sidebar);
      --glass-sheet: var(--bg);
      --glass-control: var(--bg);
      --glass-control-hover: var(--sidebar);
      --glass-surface: var(--sidebar);
      --glass-modal: var(--bg);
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
    background: transparent;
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
    background: var(--glass-canvas);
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
    min-height: 46px;
    /* Room for native macOS overlay traffic lights */
    padding: 8px 14px 8px 80px;
    background: var(--glass-toolbar);
    backdrop-filter: blur(28px) saturate(190%);
    -webkit-backdrop-filter: blur(28px) saturate(190%);
    border-bottom: 1px solid var(--glass-border);
    box-shadow: inset 0 1px 0 var(--glass-highlight);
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
    border: 1px solid var(--glass-border);
    background: var(--glass-control);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11px;
    white-space: nowrap;
  }

  .tool-btn {
    appearance: none;
    background: var(--glass-control);
    color: var(--text);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    padding: 4px 11px;
    font-family: var(--ui-font);
    font-size: 13px;
    line-height: 1.25;
    cursor: pointer;
    white-space: nowrap;
    backdrop-filter: blur(16px) saturate(160%);
    -webkit-backdrop-filter: blur(16px) saturate(160%);
    box-shadow: inset 0 1px 0 var(--glass-highlight);
    transition: background 120ms ease, border-color 120ms ease;
  }

  .tool-btn:hover:not(:disabled) {
    background: var(--glass-control-hover);
    border-color: var(--muted);
  }

  .tool-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .tool-btn-primary {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--glass-border));
    color: var(--accent);
    font-weight: 500;
  }

  .font-controls {
    gap: 3px;
  }

  .font-readout {
    min-width: 48px;
    text-align: center;
    color: var(--muted);
  }

  .canvas {
    flex: 1;
    padding: 24px 24px 64px;
  }

  .glass-sheet {
    background: var(--glass-sheet);
    backdrop-filter: blur(22px) saturate(150%);
    -webkit-backdrop-filter: blur(22px) saturate(150%);
    border: 1px solid var(--glass-border);
    border-radius: 14px;
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
  }

  .banner {
    max-width: 78ch;
    margin: 0 auto 18px;
    padding: 10px 14px;
    border: 1px solid var(--glass-border);
    border-radius: 12px;
    backdrop-filter: blur(20px) saturate(160%);
    -webkit-backdrop-filter: blur(20px) saturate(160%);
    box-shadow: inset 0 1px 0 var(--glass-highlight);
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

  .banner-warning {
    background: var(--warning-bg);
    color: var(--text);
  }

  .empty-state {
    max-width: 44ch;
    margin: 16vh auto 0;
    padding: 32px 28px;
    text-align: center;
  }

  .empty-heading {
    font-family: var(--doc-font);
    font-size: 19px;
    line-height: 1.45;
    margin: 0 0 20px;
  }

  .empty-actions {
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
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
    padding: 1px 5px;
    border: 1px solid var(--glass-border);
    border-radius: 4px;
    background: var(--glass-surface);
  }

  .plain-view {
    max-width: 92ch;
    margin: 0 auto;
    padding: 20px;
  }

  .plain-text {
    margin: 0;
    padding: 16px;
    background: var(--glass-surface);
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    font-family: var(--mono-font);
    font-size: calc(var(--doc-font-size) * 0.82);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .doc-body {
    max-width: 78ch;
    margin: 0 auto;
    padding: 34px 40px 42px;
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
    margin-top: 0.1em;
    padding-bottom: 0.25em;
    border-bottom: 1px solid var(--glass-border);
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
    padding: 4px 0 4px 1em;
    border-left: 3px solid var(--glass-border);
    color: var(--muted);
  }

  .doc-body :global(code) {
    font-family: var(--mono-font);
    font-size: 0.85em;
    background: var(--glass-surface);
    border: 1px solid var(--glass-border);
    padding: 0.08em 0.35em;
    border-radius: 5px;
  }

  .doc-body :global(pre) {
    background: var(--glass-surface);
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    padding: 13px 15px;
    overflow-x: auto;
    line-height: 1.45;
    box-shadow: inset 0 1px 0 var(--glass-highlight);
  }

  .doc-body :global(pre code) {
    background: transparent;
    border: 0;
    padding: 0;
    font-size: 0.84em;
  }

  .doc-body :global(table) {
    width: 100%;
    border-collapse: separate;
    border-spacing: 0;
    font-family: var(--ui-font);
    font-size: 0.86em;
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    overflow: hidden;
  }

  .doc-body :global(th),
  .doc-body :global(td) {
    text-align: left;
    padding: 7px 11px;
    border-bottom: 1px solid var(--glass-border);
    border-right: 1px solid var(--glass-border);
  }

  .doc-body :global(th:last-child),
  .doc-body :global(td:last-child) {
    border-right: 0;
  }

  .doc-body :global(tr:last-child td) {
    border-bottom: 0;
  }

  .doc-body :global(th) {
    background: var(--glass-surface);
    font-weight: 600;
  }

  .doc-body :global(hr) {
    border: 0;
    border-top: 1px solid var(--glass-border);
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
    border: 1px solid var(--glass-border);
    border-radius: 10px;
  }

  .doc-body :global(.local-image-slot),
  .doc-body :global(.local-image-missing) {
    color: var(--muted);
    font-family: var(--mono-font);
    font-size: 0.82em;
  }

  .doc-body :global(.diagram-block) {
    margin: 1em 0;
    padding: 14px;
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    background: var(--glass-surface);
    overflow-x: auto;
  }

  .doc-body :global(.diagram-error) {
    margin: 1em 0;
    padding: 10px 12px;
    border: 1px solid var(--glass-border);
    border-radius: 10px;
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

  .drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: var(--backdrop-scrim);
    backdrop-filter: blur(18px) saturate(160%);
    -webkit-backdrop-filter: blur(18px) saturate(160%);
    pointer-events: none;
  }

  .drop-card {
    padding: 28px 36px;
    border-radius: 16px;
    border: 1.5px dashed var(--accent);
    background: var(--glass-modal);
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
    text-align: center;
  }

  .drop-title {
    margin: 0 0 6px;
    font-size: 16px;
    font-weight: 600;
  }

  .drop-hint {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }

  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    background: var(--backdrop-scrim);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
  }

  .modal {
    width: 100%;
    max-width: 520px;
    background: var(--glass-modal);
    color: var(--text);
    backdrop-filter: blur(32px) saturate(185%);
    -webkit-backdrop-filter: blur(32px) saturate(185%);
    border: 1px solid var(--glass-border);
    border-radius: 16px;
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
    padding: 20px 22px;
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
    padding: 10px 12px;
    background: var(--glass-surface);
    border: 1px solid var(--glass-border);
    border-radius: 10px;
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
    border-radius: 8px;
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
      padding-left: 76px;
    }

    .canvas {
      padding: 16px 14px 48px;
    }

    .doc-body {
      padding: 22px 20px 30px;
    }
  }
</style>
