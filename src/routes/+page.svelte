<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import VirtualList from "$lib/VirtualList.svelte";
  import type {
    AppSettings,
    FileEventPayload,
    FileRow,
    IndexedOpenResult,
    PendingStartup,
    ProjectSummary,
    ReloadResult,
    RenderedDocument,
  } from "$lib/types";

  const MIN_FONT_SIZE = 13;
  const MAX_FONT_SIZE = 24;
  const DEFAULT_FONT_SIZE = 17;
  const MIN_SIDEBAR_WIDTH = 200;
  const MAX_SIDEBAR_WIDTH = 420;
  const DEFAULT_SIDEBAR_WIDTH = 256;
  const NARROW_BREAKPOINT = 760;
  const SAFE_DATA_URI = /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/;
  const ALLOWED_LINK_SCHEME = /^(https?:\/\/|mailto:)/i;

  let projects = $state<ProjectSummary[]>([]);
  let inboxFiles = $state<FileRow[]>([]);
  let projectFiles = $state<FileRow[]>([]);
  let viewMode = $state<"inbox" | number>("inbox");
  let selectedIndex = $state(0);

  let doc = $state<RenderedDocument | null>(null);
  let activeIndexedFileId = $state<number | null>(null);
  let errorMsg = $state<string | null>(null);
  let fileMissing = $state(false);
  let loading = $state(false);
  let dragActive = $state(false);
  let devMode = $state(false);
  let hasClaudePlans = $state(false);

  let sidebarWidth = $state(DEFAULT_SIDEBAR_WIDTH);
  let sidebarOpen = $state(true);
  let isNarrow = $state(false);
  let fontSize = $state(DEFAULT_FONT_SIZE);
  let editorCommand = $state("default");
  let isResizing = $state(false);

  let pendingUrl = $state<string | null>(null);
  let linkError = $state<string | null>(null);
  let lastFocusedLink: HTMLAnchorElement | null = null;
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);
  let docArticleEl = $state<HTMLElement | null>(null);
  let readerPaneEl = $state<HTMLElement | null>(null);

  let renderToken = 0;

  let visibleFiles = $derived(viewMode === "inbox" ? inboxFiles : projectFiles);
  let totalInboxCount = $derived(inboxFiles.length);
  let claudePlansAdded = $derived(
    projects.some((p) => p.name.toLowerCase() === "plans"),
  );
  let activeProject = $derived(
    typeof viewMode === "number"
      ? (projects.find((p) => p.id === viewMode) ?? null)
      : null,
  );
  let effectiveSidebarVisible = $derived(sidebarOpen);

  onMount(() => {
    const syncViewport = () => {
      const nowNarrow = window.innerWidth <= NARROW_BREAKPOINT;
      if (nowNarrow && !isNarrow) {
        sidebarOpen = false;
      } else if (!nowNarrow && isNarrow) {
        sidebarOpen = true;
      }
      isNarrow = nowNarrow;
    };
    isNarrow = window.innerWidth <= NARROW_BREAKPOINT;
    if (isNarrow) sidebarOpen = false;
    window.addEventListener("resize", syncViewport);

    const unlisteners: UnlistenFn[] = [];
    let disposed = false;

    void (async () => {
      try {
        const [isDev, hasPlans, saved] = await Promise.all([
          invoke<boolean>("is_dev_mode"),
          invoke<boolean>("has_claude_plans_folder"),
          invoke<AppSettings>("get_settings"),
        ]);
        if (disposed) return;
        devMode = isDev;
        hasClaudePlans = hasPlans;
        sidebarWidth = clampSidebarWidth(saved.sidebarWidth);
        fontSize = clampFontSize(saved.fontSize);
        editorCommand = saved.editorCommand;
      } catch {
        // Keep safe defaults if startup metadata load fails.
      }

      await refreshLists();

      const listeners = await Promise.all([
        listen<FileEventPayload>("file-opened", (event) => {
          void openBySessionFileId(event.payload.fileId);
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
        listen("inbox-updated", () => {
          void refreshLists();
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
          await openBySessionFileId(startup.fileIds[startup.fileIds.length - 1]);
        }
      } catch (err) {
        errorMsg = String(err);
      }
    })();

    return () => {
      disposed = true;
      window.removeEventListener("resize", syncViewport);
      for (const unlisten of unlisteners) unlisten();
    };
  });

  function clampFontSize(size: number): number {
    return Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, size));
  }

  function clampSidebarWidth(width: number): number {
    return Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Math.round(width)));
  }

  async function persistSettings(): Promise<void> {
    try {
      await invoke("update_settings", {
        settings: {
          sidebarWidth,
          fontSize,
          editorCommand,
        },
      });
    } catch {
      // Avoid noisy errors for background preference writes.
    }
  }

  function setFontSize(next: number): void {
    fontSize = clampFontSize(next);
    void persistSettings();
  }

  function setEditor(next: string): void {
    editorCommand = next;
    void persistSettings();
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function refreshLists(): Promise<void> {
    try {
      const [nextProjects, nextInbox] = await Promise.all([
        invoke<ProjectSummary[]>("list_projects"),
        invoke<FileRow[]>("list_inbox"),
      ]);
      projects = nextProjects;
      inboxFiles = nextInbox;

      if (typeof viewMode === "number") {
        if (!nextProjects.some((p) => p.id === viewMode)) {
          viewMode = "inbox";
          projectFiles = [];
        } else {
          projectFiles = await invoke<FileRow[]>("list_project_files", {
            projectId: viewMode,
          });
        }
      }

      if (selectedIndex >= visibleFiles.length) {
        selectedIndex = Math.max(0, visibleFiles.length - 1);
      }
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function switchView(next: "inbox" | number): Promise<void> {
    viewMode = next;
    selectedIndex = 0;
    if (typeof next === "number") {
      try {
        projectFiles = await invoke<FileRow[]>("list_project_files", {
          projectId: next,
        });
      } catch (err) {
        errorMsg = String(err);
      }
    }
  }

  async function addFolder(): Promise<void> {
    errorMsg = null;
    try {
      const added = await invoke<ProjectSummary | null>("add_project_folder");
      if (added) {
        await refreshLists();
      }
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function addClaudePlans(): Promise<void> {
    errorMsg = null;
    try {
      await invoke<ProjectSummary>("add_claude_plans_folder");
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function toggleMute(project: ProjectSummary): Promise<void> {
    try {
      await invoke("toggle_project_muted", {
        projectId: project.id,
        muted: !project.muted,
      });
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function removeProject(project: ProjectSummary): Promise<void> {
    try {
      await invoke("remove_project", { projectId: project.id });
      if (viewMode === project.id) {
        viewMode = "inbox";
        projectFiles = [];
      }
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function markAllRead(): Promise<void> {
    try {
      await invoke("mark_all_read", {
        projectId: typeof viewMode === "number" ? viewMode : null,
      });
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function markCurrentUnread(): Promise<void> {
    const targetId =
      activeIndexedFileId ?? visibleFiles[selectedIndex]?.id ?? null;
    if (targetId === null) return;
    try {
      await invoke("mark_unread", { fileId: targetId });
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function openInEditor(): Promise<void> {
    errorMsg = null;
    try {
      const fallbackIndexed =
        activeIndexedFileId === null && doc === null
          ? (visibleFiles[selectedIndex]?.id ?? null)
          : activeIndexedFileId;
      await invoke("open_in_editor", {
        indexedFileId: fallbackIndexed,
        sessionFileId: fallbackIndexed === null && doc ? doc.fileId : null,
      });
    } catch (err) {
      errorMsg = String(err);
    }
  }

  async function applyDocument(
    next: RenderedDocument,
    preserveScroll: boolean,
  ): Promise<void> {
    const scroller = readerPaneEl;
    const savedScroll = preserveScroll && scroller ? scroller.scrollTop : 0;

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
    } else if (scroller) {
      scroller.scrollTop = 0;
    }
  }

  function restoreScroll(targetY: number): void {
    const scroller = readerPaneEl;
    if (!scroller) return;
    const maxScroll = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
    scroller.scrollTop = Math.min(targetY, maxScroll);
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

  async function openIndexedFile(fileId: number, index?: number): Promise<void> {
    if (typeof index === "number") selectedIndex = index;
    loading = true;
    errorMsg = null;
    try {
      const result = await invoke<IndexedOpenResult>("open_indexed_file", {
        fileId,
      });
      activeIndexedFileId = result.indexedFileId;
      await applyDocument(result.document, false);
      if (isNarrow) sidebarOpen = false;
      await refreshLists();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      loading = false;
    }
  }

  async function openBySessionFileId(fileId: number): Promise<void> {
    loading = true;
    errorMsg = null;
    try {
      const next = await invoke<RenderedDocument>("get_document", { fileId });
      activeIndexedFileId = null;
      await applyDocument(next, false);
      if (isNarrow) sidebarOpen = false;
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
        activeIndexedFileId = null;
        await applyDocument(picked, false);
        if (isNarrow) sidebarOpen = false;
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
      activeIndexedFileId = null;
      await applyDocument(fixture, false);
      if (isNarrow) sidebarOpen = false;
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

  function startSidebarResize(event: PointerEvent): void {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = sidebarWidth;
    isResizing = true;

    const onMove = (moveEvent: PointerEvent) => {
      sidebarWidth = clampSidebarWidth(startWidth + (moveEvent.clientX - startX));
    };
    const onUp = () => {
      isResizing = false;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      void persistSettings();
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function handleSplitterKeydown(event: KeyboardEvent): void {
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      sidebarWidth = clampSidebarWidth(sidebarWidth - 16);
      void persistSettings();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      sidebarWidth = clampSidebarWidth(sidebarWidth + 16);
      void persistSettings();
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
    if (event.key === "Escape") {
      if (pendingUrl !== null) {
        event.preventDefault();
        closeLinkModal();
        return;
      }
      if (isNarrow && sidebarOpen) {
        event.preventDefault();
        sidebarOpen = false;
        return;
      }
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
      if (key === "\\") {
        event.preventDefault();
        sidebarOpen = !sidebarOpen;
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
      return;
    }

    if (pendingUrl !== null || isEditableTarget(event.target)) {
      return;
    }

    if (event.key === "j") {
      if (visibleFiles.length > 0) {
        event.preventDefault();
        selectedIndex = Math.min(visibleFiles.length - 1, selectedIndex + 1);
      }
    } else if (event.key === "k") {
      if (visibleFiles.length > 0) {
        event.preventDefault();
        selectedIndex = Math.max(0, selectedIndex - 1);
      }
    } else if (event.key === "Enter" && visibleFiles.length > 0) {
      const focused = document.activeElement;
      if (focused && (focused.tagName === "BUTTON" || focused.tagName === "A")) {
        return;
      }
      const item = visibleFiles[selectedIndex];
      if (item) {
        event.preventDefault();
        void openIndexedFile(item.id, selectedIndex);
      }
    } else if (event.key === "u") {
      if (activeIndexedFileId !== null || visibleFiles[selectedIndex]) {
        event.preventDefault();
        void markCurrentUnread();
      }
    } else if (event.key === "e") {
      if (doc || visibleFiles[selectedIndex]) {
        event.preventDefault();
        void openInEditor();
      }
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class={["app-frame", { resizing: isResizing, narrow: isNarrow }]}>
  {#if effectiveSidebarVisible}
    <aside
      class={["sidebar", "glass-card", { "sidebar-drawer": isNarrow }]}
      style:width={isNarrow ? "min(290px, calc(100vw - 24px))" : `${sidebarWidth}px`}
      aria-label="Inbox and projects"
    >
      <div class="sidebar-top-drag" data-tauri-drag-region>
        <span class="brand-title" data-tauri-drag-region>Unskim</span>
        {#if isNarrow}
          <button
            type="button"
            class="icon-btn"
            onclick={() => (sidebarOpen = false)}
            aria-label="Close sidebar"
          >
            &times;
          </button>
        {/if}
      </div>

      <nav class="nav-section" aria-label="Views">
        <button
          type="button"
          class={["nav-item", { active: viewMode === "inbox" }]}
          onclick={() => switchView("inbox")}
        >
          <span>Inbox</span>
          {#if totalInboxCount > 0}
            <span class="nav-count">{totalInboxCount}</span>
          {/if}
        </button>

        {#if projects.length > 0}
          <div class="section-label">Projects</div>
          <div class="projects-list">
            {#each projects as project (project.id)}
              <div class={["project-row", { muted: project.muted }]}>
                <button
                  type="button"
                  class={[
                    "nav-item",
                    "project-select",
                    { active: viewMode === project.id },
                  ]}
                  onclick={() => switchView(project.id)}
                  title={project.name}
                >
                  <span class="project-name">{project.name}</span>
                  {#if project.muted}
                    <span class="muted-tag">Muted</span>
                  {:else if project.unreadCount + project.changedCount > 0}
                    <span class="nav-count">
                      {project.unreadCount + project.changedCount}
                    </span>
                  {/if}
                </button>
                <div class="project-actions">
                  <button
                    type="button"
                    class="icon-btn"
                    onclick={() => toggleMute(project)}
                    aria-label={project.muted
                      ? `Unmute ${project.name}`
                      : `Mute ${project.name}`}
                    title={project.muted ? "Unmute folder" : "Mute folder"}
                  >
                    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      {#if project.muted}
                        <path d="M2 2l12 12" />
                        <path d="M6 3.2A4 4 0 0 1 12 7c0 1.4.4 2.6.9 3.4" />
                        <path d="M4.2 5.4A4 4 0 0 0 4 7c0 2.5-1 4-1.5 4.5h8.3" />
                      {:else}
                        <path d="M8 2a4 4 0 0 0-4 4c0 3-1 4.5-1.5 5h11c-.5-.5-1.5-2-1.5-5a4 4 0 0 0-4-4Z" />
                        <path d="M6.5 13a1.5 1.5 0 0 0 3 0" />
                      {/if}
                    </svg>
                  </button>
                  <button
                    type="button"
                    class="icon-btn icon-btn-danger"
                    onclick={() => removeProject(project)}
                    aria-label={`Remove ${project.name} from inbox`}
                    title="Remove from inbox (files stay on disk)"
                  >
                    <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true">
                      <path d="M4 4l8 8M12 4l-8 8" />
                    </svg>
                  </button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </nav>

      {#if projects.length > 0}
        <div class="list-header">
          <span class="section-label-inline">
            {viewMode === "inbox" ? "Needs reading" : (activeProject?.name ?? "Files")}
          </span>
          {#if totalInboxCount > 0 || (activeProject && activeProject.unreadCount + activeProject.changedCount > 0)}
            <button type="button" class="link-btn" onclick={markAllRead}>
              Mark all read
            </button>
          {/if}
        </div>

        {#if visibleFiles.length === 0}
          <div class="sidebar-empty">
            <p class="sidebar-empty-text">
              {viewMode === "inbox" ? "Nothing new" : "No Markdown files found"}
            </p>
            <p class="sidebar-empty-hint">
              {viewMode === "inbox"
                ? "New or changed files appear here."
                : "Try adding another folder."}
            </p>
          </div>
        {:else}
          <VirtualList
            items={visibleFiles}
            {selectedIndex}
            activeFileId={activeIndexedFileId}
            showProjectName={viewMode === "inbox"}
            onSelect={(idx) => (selectedIndex = idx)}
            onOpen={(fid, idx) => void openIndexedFile(fid, idx)}
          />
        {/if}

        <div class="sidebar-footer">
          <button type="button" class="pill-btn footer-btn" onclick={addFolder}>
            Add folder
          </button>
          {#if hasClaudePlans && !claudePlansAdded}
            <button
              type="button"
              class="pill-btn footer-btn"
              onclick={addClaudePlans}
              title="Watch ~/.claude/plans"
            >
              Claude plans
            </button>
          {/if}
        </div>
      {:else}
        <div class="sidebar-quiet-hint">
          <p class="sidebar-empty-hint">
            Watched folders stay read-only. Nothing is moved or edited.
          </p>
        </div>
      {/if}
    </aside>

    {#if isNarrow}
      <button
        type="button"
        class="drawer-scrim"
        aria-label="Close sidebar"
        onclick={() => (sidebarOpen = false)}
      ></button>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        class="splitter"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize sidebar"
        aria-valuemin={MIN_SIDEBAR_WIDTH}
        aria-valuemax={MAX_SIDEBAR_WIDTH}
        aria-valuenow={sidebarWidth}
        tabindex="0"
        onpointerdown={startSidebarResize}
        onkeydown={handleSplitterKeydown}
      ></div>
    {/if}
  {/if}

  <div class="main-column">
    <header class="toolbar-shell" data-tauri-drag-region>
      <div
        class={[
          "floating-toolbar",
          "glass-pill",
          { "with-traffic-lights": !effectiveSidebarVisible },
        ]}
        data-tauri-drag-region
      >
        <div class="toolbar-left" data-tauri-drag-region>
          <button
            type="button"
            class="pill-btn pill-icon"
            onclick={() => (sidebarOpen = !sidebarOpen)}
            aria-label={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
            aria-expanded={sidebarOpen}
            title="Toggle sidebar (Cmd+\)"
          >
            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="2" y="2.5" width="12" height="11" rx="2" />
              <line x1="6" y1="2.5" x2="6" y2="13.5" />
            </svg>
          </button>

          <span class="doc-title" data-tauri-drag-region>
            {doc
              ? doc.fileName
              : viewMode === "inbox"
                ? "Inbox"
                : (activeProject?.name ?? "Files")}
          </span>

          {#if doc}
            <span class="meta hide-narrow" data-tauri-drag-region>
              {formatBytes(doc.byteLen)}
            </span>
            {#if doc.mode === "plainText"}
              <span class="meta-badge">Plain text</span>
            {/if}
            {#if doc.truncated}
              <span class="meta-badge">4 MB cap</span>
            {/if}
            {#if doc.blockedRemoteImages > 0}
              <span class="meta-badge hide-narrow">
                {doc.blockedRemoteImages} blocked
              </span>
            {/if}
          {/if}
        </div>

        <div class="toolbar-right">
          {#if activeIndexedFileId !== null}
            <button
              type="button"
              class="pill-btn"
              onclick={markCurrentUnread}
              title="Mark unread (u)"
            >
              Unread
            </button>
          {/if}

          {#if doc}
            <div class="editor-group">
              <label class="select-wrap" title="Editor for 'e' shortcut">
                <select
                  class="editor-select"
                  aria-label="Editor"
                  value={editorCommand}
                  onchange={(e) =>
                    setEditor((e.currentTarget as HTMLSelectElement).value)}
                >
                  <option value="default">Default</option>
                  <option value="code">VS Code</option>
                  <option value="cursor">Cursor</option>
                  <option value="zed">Zed</option>
                  <option value="subl">Sublime</option>
                </select>
                <svg class="select-chevron" viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3 4.5L6 7.5L9 4.5" />
                </svg>
              </label>
              <button
                type="button"
                class="pill-btn"
                onclick={openInEditor}
                title="Open in editor (e)"
              >
                Edit
              </button>
            </div>
          {/if}

          <div class="font-segment" role="group" aria-label="Text size">
            <button
              type="button"
              class="seg-btn"
              onclick={() => setFontSize(fontSize - 1)}
              disabled={fontSize <= MIN_FONT_SIZE}
              aria-label="Decrease text size"
              title="Cmd+-"
            >
              &minus;
            </button>
            <button
              type="button"
              class="seg-btn seg-readout"
              onclick={() => setFontSize(DEFAULT_FONT_SIZE)}
              title="Reset text size (Cmd+0)"
            >
              {fontSize}px
            </button>
            <button
              type="button"
              class="seg-btn"
              onclick={() => setFontSize(fontSize + 1)}
              disabled={fontSize >= MAX_FONT_SIZE}
              aria-label="Increase text size"
              title="Cmd+="
            >
              +
            </button>
          </div>

          <button
            type="button"
            class="pill-btn pill-btn-primary"
            onclick={openFile}
            disabled={loading}
            title="Open Markdown file (Cmd+O)"
          >
            Open&hellip;
          </button>
        </div>
      </div>
    </header>

    <main class="reader-pane" bind:this={readerPaneEl}>
      {#if errorMsg}
        <div class="banner banner-error glass-card" role="alert">
          <span>{errorMsg}</span>
          <button
            type="button"
            class="pill-btn"
            onclick={() => (errorMsg = null)}
          >
            Dismiss
          </button>
        </div>
      {/if}

      {#if fileMissing && doc}
        <div class="banner banner-warning glass-card" role="status">
          <span>
            File moved or deleted. Open it again or drop a Markdown file here.
          </span>
          <button type="button" class="pill-btn" onclick={openFile}>
            Open&hellip;
          </button>
        </div>
      {/if}

      {#if !doc}
        <section class="empty-state glass-card" aria-label="No file open">
          {#if projects.length === 0}
            <p class="empty-heading">Add a folder to start your inbox</p>
            <p class="empty-sub">
              See every new or changed Markdown file across your projects without moving anything.
            </p>
            <div class="empty-actions">
              <button
                type="button"
                class="pill-btn pill-btn-primary"
                onclick={addFolder}
              >
                Add a folder
              </button>
              {#if hasClaudePlans}
                <button
                  type="button"
                  class="pill-btn"
                  onclick={addClaudePlans}
                >
                  Watch ~/.claude/plans
                </button>
              {/if}
              {#if devMode}
                <button
                  type="button"
                  class="pill-btn"
                  onclick={openEvilFixture}
                >
                  Test fixtures/evil.md
                </button>
              {/if}
            </div>
          {:else}
            <p class="empty-heading">Nothing new</p>
            <p class="empty-sub">
              Pick a document from the sidebar, press <kbd>Enter</kbd>, or open a file directly.
            </p>
            <div class="empty-actions">
              <button
                type="button"
                class="pill-btn pill-btn-primary"
                onclick={openFile}
              >
                Open file&hellip;
              </button>
              {#if devMode}
                <button
                  type="button"
                  class="pill-btn"
                  onclick={openEvilFixture}
                >
                  Test fixtures/evil.md
                </button>
              {/if}
            </div>
          {/if}
          <p class="empty-hint">
            <span class="kbd-pair"><kbd>j</kbd>/<kbd>k</kbd> move</span>
            <span class="kbd-pair"><kbd>Enter</kbd> open</span>
            <span class="kbd-pair"><kbd>u</kbd> unread</span>
            <span class="kbd-pair"><kbd>e</kbd> edit</span>
            <span class="kbd-pair"><kbd>&#8984;O</kbd> open file</span>
            <span class="kbd-pair"><kbd>&#8984;\</kbd> sidebar</span>
            <span class="kbd-pair"><kbd>&#8984;=</kbd>/<kbd>&#8984;&minus;</kbd> size</span>
          </p>
        </section>
      {:else if doc.mode === "plainText"}
        <section
          class="plain-view glass-card"
          style="--doc-font-size: {fontSize}px"
          aria-label="Plain text document"
        >
          <pre class="plain-text">{doc.plainText}</pre>
        </section>
      {:else}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <article
          class="doc-body glass-card"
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
</div>

{#if dragActive}
  <div class="drop-overlay" aria-live="polite">
    <div class="drop-card glass-card">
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
      class="modal glass-modal"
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
          class="pill-btn"
          bind:this={cancelBtnEl}
          onclick={closeLinkModal}
        >
          Cancel
        </button>
        <button
          type="button"
          class="pill-btn pill-btn-primary"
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
    --text: #16181d;
    --muted: #464e59;
    --accent: #1d4ed8;
    --danger: #b42318;
    --added: rgba(227, 244, 229, 0.88);
    --removed: rgba(251, 229, 229, 0.88);

    /* Frosted Gaussian blur tokens layered over native macOS hudWindow vibrancy */
    --glass-sidebar: rgba(246, 247, 250, 0.62);
    --glass-pill: rgba(252, 253, 255, 0.68);
    --glass-card: rgba(255, 255, 255, 0.8);
    --glass-modal: rgba(255, 255, 255, 0.9);
    --glass-control: rgba(255, 255, 255, 0.64);
    --glass-control-hover: rgba(255, 255, 255, 0.92);
    --glass-surface: rgba(241, 243, 247, 0.82);
    --glass-border: rgba(22, 24, 29, 0.12);
    --glass-highlight: rgba(255, 255, 255, 0.84);
    --glass-shadow: 0 10px 28px rgba(15, 23, 42, 0.08);
    --warning-bg: rgba(255, 244, 214, 0.88);
    --backdrop-scrim: rgba(15, 23, 42, 0.24);

    --syn-keyword: #7c2ae8;
    --syn-string: #1a6f3a;
    --syn-comment: #525b66;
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
      --text: #f2f4f7;
      --muted: #c2c8d1;
      --accent: #8ab0ff;
      --danger: #f97066;
      --added: rgba(31, 58, 39, 0.84);
      --removed: rgba(68, 38, 42, 0.86);

      --glass-sidebar: rgba(30, 33, 40, 0.64);
      --glass-pill: rgba(38, 42, 50, 0.68);
      --glass-card: rgba(26, 29, 36, 0.78);
      --glass-modal: rgba(32, 35, 42, 0.9);
      --glass-control: rgba(255, 255, 255, 0.09);
      --glass-control-hover: rgba(255, 255, 255, 0.17);
      --glass-surface: rgba(18, 20, 25, 0.6);
      --glass-border: rgba(255, 255, 255, 0.14);
      --glass-highlight: rgba(255, 255, 255, 0.15);
      --glass-shadow: 0 14px 34px rgba(0, 0, 0, 0.36);
      --warning-bg: rgba(94, 68, 20, 0.78);
      --backdrop-scrim: rgba(0, 0, 0, 0.44);

      --syn-keyword: #c792ea;
      --syn-string: #a3be8c;
      --syn-comment: #a3abb6;
      --syn-number: #e5a972;
      --syn-title: #8ab0ff;
    }
  }

  @media (prefers-reduced-transparency: reduce) {
    :root {
      --glass-sidebar: var(--sidebar);
      --glass-pill: var(--sidebar);
      --glass-card: var(--bg);
      --glass-modal: var(--bg);
      --glass-control: var(--bg);
      --glass-control-hover: var(--sidebar);
      --glass-surface: var(--sidebar);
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
    height: 100%;
    overflow: hidden;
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

  .app-frame {
    position: relative;
    height: 100vh;
    width: 100vw;
    display: flex;
    padding: 10px;
    background: transparent;
    color: var(--text);
  }

  .app-frame.resizing {
    cursor: col-resize;
    user-select: none;
  }

  .glass-card {
    background: var(--glass-card);
    backdrop-filter: blur(36px) saturate(185%);
    -webkit-backdrop-filter: blur(36px) saturate(185%);
    border: 1px solid var(--glass-border);
    border-radius: 14px;
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
  }

  .glass-pill {
    background: var(--glass-pill);
    backdrop-filter: blur(40px) saturate(190%);
    -webkit-backdrop-filter: blur(40px) saturate(190%);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
  }

  .glass-modal {
    background: var(--glass-modal);
    backdrop-filter: blur(42px) saturate(190%);
    -webkit-backdrop-filter: blur(42px) saturate(190%);
    border: 1px solid var(--glass-border);
    border-radius: 16px;
    box-shadow:
      inset 0 1px 0 var(--glass-highlight),
      var(--glass-shadow);
  }

  .sidebar {
    background: var(--glass-sidebar);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    min-width: 200px;
    max-width: 420px;
    min-height: 0;
    overflow: hidden;
  }

  .sidebar-drawer {
    position: fixed;
    top: 10px;
    left: 10px;
    bottom: 10px;
    z-index: 35;
    max-width: calc(100vw - 24px);
    background: var(--glass-modal);
  }

  .drawer-scrim {
    position: fixed;
    inset: 0;
    z-index: 30;
    border: 0;
    background: var(--backdrop-scrim);
    cursor: pointer;
  }

  /* Matches the 44px floating toolbar band so top borders align cleanly */
  .sidebar-top-drag {
    height: 44px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 10px 0 76px;
    border-bottom: 1px solid var(--glass-border);
  }

  .brand-title {
    font-size: 13px;
    font-weight: 650;
    color: var(--text);
  }

  .nav-section {
    padding: 8px 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex-shrink: 0;
  }

  .section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    padding: 10px 8px 3px;
    letter-spacing: 0.03em;
    text-transform: uppercase;
  }

  .section-label-inline {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    letter-spacing: 0.03em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .projects-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 168px;
    overflow-y: auto;
  }

  .project-row {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .project-row.muted .project-name {
    opacity: 0.72;
  }

  .project-actions {
    display: flex;
    align-items: center;
    gap: 1px;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .project-row:hover .project-actions,
  .project-row:focus-within .project-actions,
  .project-row.muted .project-actions {
    opacity: 1;
  }

  .muted-tag {
    font-size: 10.5px;
    color: var(--muted);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    padding: 0 6px;
    flex-shrink: 0;
  }

  .nav-item {
    appearance: none;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    padding: 5px 10px;
    border-radius: 999px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    cursor: pointer;
    text-align: left;
  }

  .project-select {
    flex: 1;
    min-width: 0;
  }

  .project-name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .nav-item:hover {
    background: var(--glass-control);
  }

  .nav-item.active {
    background: var(--glass-control-hover);
    border-color: var(--glass-border);
    font-weight: 600;
  }

  .nav-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    padding: 0 6px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .icon-btn {
    appearance: none;
    border: 1px solid transparent;
    background: transparent;
    color: var(--muted);
    font-family: var(--ui-font);
    font-size: 13px;
    width: 24px;
    height: 24px;
    padding: 0;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-btn:hover {
    background: var(--glass-control);
    color: var(--text);
  }

  .icon-btn-danger:hover {
    color: var(--danger);
  }

  .list-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 12px 4px;
    border-top: 1px solid var(--glass-border);
    flex-shrink: 0;
  }

  .link-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--accent);
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 500;
    padding: 2px 4px;
    cursor: pointer;
    white-space: nowrap;
  }

  .link-btn:hover {
    text-decoration: underline;
  }

  .sidebar-empty,
  .sidebar-quiet-hint {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 20px 16px;
    text-align: center;
  }

  .sidebar-quiet-hint {
    border-top: 1px solid var(--glass-border);
  }

  .sidebar-empty-text {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .sidebar-empty-hint {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--muted);
  }

  .sidebar-footer {
    display: flex;
    gap: 6px;
    padding: 8px;
    border-top: 1px solid var(--glass-border);
    flex-shrink: 0;
  }

  .footer-btn {
    flex: 1;
    justify-content: center;
  }

  .splitter {
    width: 10px;
    flex-shrink: 0;
    cursor: col-resize;
    position: relative;
  }

  .splitter:focus-visible::after,
  .splitter:hover::after {
    content: "";
    position: absolute;
    top: 24px;
    bottom: 24px;
    left: 4px;
    width: 2px;
    border-radius: 2px;
    background: var(--accent);
  }

  .main-column {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .toolbar-shell {
    flex-shrink: 0;
  }

  .floating-toolbar {
    width: 100%;
    min-height: 44px;
    padding: 5px 8px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: nowrap;
  }

  .floating-toolbar.with-traffic-lights {
    padding-left: 78px;
  }

  .toolbar-left,
  .toolbar-right,
  .editor-group {
    display: flex;
    align-items: center;
    gap: 6px;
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
    font-size: 12px;
    flex-shrink: 0;
  }

  .meta-badge {
    color: var(--muted);
    border: 1px solid var(--glass-border);
    background: var(--glass-control);
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 11px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pill-btn {
    appearance: none;
    background: var(--glass-control);
    color: var(--text);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    padding: 4px 11px;
    font-family: var(--ui-font);
    font-size: 12.5px;
    line-height: 1.25;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    cursor: pointer;
    white-space: nowrap;
    box-shadow: inset 0 1px 0 var(--glass-highlight);
    transition: background 120ms ease, border-color 120ms ease;
  }

  .pill-btn:hover:not(:disabled) {
    background: var(--glass-control-hover);
    border-color: var(--muted);
  }

  .pill-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .pill-btn-primary {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--glass-border));
    color: var(--accent);
    font-weight: 600;
  }

  .pill-icon {
    width: 28px;
    height: 28px;
    padding: 0;
    flex-shrink: 0;
  }

  /* Unified segmented pill for text size (- | 17px | +) */
  .font-segment {
    display: inline-flex;
    align-items: center;
    background: var(--glass-control);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    box-shadow: inset 0 1px 0 var(--glass-highlight);
    overflow: hidden;
  }

  .seg-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 12.5px;
    line-height: 1.25;
    padding: 4px 8px;
    cursor: pointer;
    white-space: nowrap;
  }

  .seg-btn + .seg-btn {
    border-left: 1px solid var(--glass-border);
  }

  .seg-btn:hover:not(:disabled) {
    background: var(--glass-control-hover);
  }

  .seg-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .seg-readout {
    min-width: 44px;
    color: var(--muted);
    font-size: 12px;
  }

  .select-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .editor-select {
    appearance: none;
    background: var(--glass-control);
    color: var(--text);
    border: 1px solid var(--glass-border);
    border-radius: 999px;
    padding: 4px 24px 4px 10px;
    font-family: var(--ui-font);
    font-size: 12px;
    cursor: pointer;
    box-shadow: inset 0 1px 0 var(--glass-highlight);
  }

  .editor-select:hover {
    background: var(--glass-control-hover);
  }

  .select-chevron {
    position: absolute;
    right: 9px;
    color: var(--muted);
    pointer-events: none;
  }

  .reader-pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 2px 28px;
  }

  .banner {
    max-width: 78ch;
    margin: 0 auto 12px;
    padding: 10px 14px;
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
    max-width: 48ch;
    margin: 14vh auto 0;
    padding: 34px 30px;
    text-align: center;
  }

  .empty-heading {
    font-family: var(--doc-font);
    font-size: 21px;
    line-height: 1.35;
    margin: 0 0 10px;
  }

  .empty-sub {
    margin: 0 0 22px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
  }

  .empty-actions {
    display: flex;
    justify-content: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 22px;
  }

  .empty-hint {
    color: var(--muted);
    font-size: 11.5px;
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px 12px;
    line-height: 1.6;
  }

  .kbd-pair {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }

  kbd {
    font-family: var(--ui-font);
    font-size: 11px;
    font-weight: 500;
    padding: 1px 5px;
    border: 1px solid var(--glass-border);
    border-radius: 5px;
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

  /* Remove redundant bullet markers on GFM task lists */
  .doc-body :global(ul:has(> li > input[type="checkbox"])) {
    list-style: none;
    padding-left: 0.15em;
  }

  .doc-body :global(li:has(> input[type="checkbox"])) {
    margin-bottom: 0.3em;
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
    margin-right: 0.5em;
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
    backdrop-filter: blur(22px) saturate(160%);
    -webkit-backdrop-filter: blur(22px) saturate(160%);
    pointer-events: none;
  }

  .drop-card {
    padding: 28px 36px;
    border: 1.5px dashed var(--accent);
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
    backdrop-filter: blur(14px);
    -webkit-backdrop-filter: blur(14px);
  }

  .modal {
    width: 100%;
    max-width: 520px;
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

  @media (max-width: 760px) {
    .hide-narrow {
      display: none;
    }

    .floating-toolbar {
      gap: 6px;
      padding: 5px 8px;
    }

    .floating-toolbar.with-traffic-lights {
      padding-left: 78px;
    }

    .doc-body {
      padding: 22px 22px 30px;
    }
  }
</style>
