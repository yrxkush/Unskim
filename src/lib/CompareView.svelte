<script lang="ts">
  import { onMount, tick } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import History from "@lucide/svelte/icons/history";
  import Info from "@lucide/svelte/icons/info";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import Minus from "@lucide/svelte/icons/minus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import TiledStrip from "$lib/TiledStrip.svelte";
  import ToolbarToggle from "$lib/ToolbarToggle.svelte";
  import WindowControls from "$lib/WindowControls.svelte";
  import { IS_WINDOWS } from "$lib/platform";
  import type {
    CompareCardData,
    CompareLineCell,
    ComparePayload,
    VersionMeta,
  } from "$lib/types";

  interface Props {
    fileName: string;
    fileMissing: boolean;
    likelyRenamed: boolean;
    historyHealthy: boolean;
    historyEnabled: boolean;
    historyError: string | null;
    banner?: string | null;
    onDismissBanner?: () => void;
    versions: VersionMeta[];
    payload: ComparePayload | null;
    loading: boolean;
    onSelectVersions: (versionIds: number[]) => void;
    onReorderVersions?: (versionIds: number[]) => void;
    onLoadMore: (versionId: number, nextOffset: number) => void;
    onRestore: (versionId: number, expectedHash: string | null) => void;
    onDeleteFileHistory: () => void;
    onClose: () => void;
  }

  let {
    fileName,
    fileMissing,
    likelyRenamed,
    historyHealthy,
    historyEnabled,
    historyError,
    banner = null,
    onDismissBanner,
    versions,
    payload,
    loading,
    onSelectVersions,
    onReorderVersions,
    onLoadMore,
    onRestore,
    onDeleteFileHistory,
    onClose,
  }: Props = $props();

  const MIN_CARD_WIDTH = 320;
  const DEFAULT_CARD_WIDTH = 336;
  const MAX_DRAG_CARD_WIDTH = 1200;
  const MIN_SELECT = 2;

  let sameWidth = $state(false);
  let minimizedIds = $state<number[]>([]);
  let maximizedId = $state<number | null>(null);
  let scrollSync = $state(true);

  let selectedIds = $state<number[]>([]);
  let cardOrder = $state<number[]>([]);
  let clearedByUser = $state(false);
  let activeCardId = $state<number | null>(null);
  let activeHunkByCard = $state<Record<number, number>>({});

  let restoreTarget = $state<VersionMeta | null>(null);
  let deleteModalOpen = $state(false);
  let restoreDialogEl = $state<HTMLDivElement | null>(null);
  let deleteDialogEl = $state<HTMLDivElement | null>(null);
  let restoreCancelEl = $state<HTMLButtonElement | null>(null);
  let deleteCancelEl = $state<HTMLButtonElement | null>(null);
  let lastTriggerEl: HTMLElement | null = null;

  let stripRef = $state<{
    focusItem: (id: number) => void;
    getScrollBody: (id: number) => HTMLElement | null;
    copyWidth: (fromId: number, toId: number) => void;
  } | null>(null);
  let lastSyncedPayloadKey = "";

  function sortChronological(list: VersionMeta[]): VersionMeta[] {
    return [...list].sort(
      (a, b) =>
        a.versionNumber - b.versionNumber ||
        a.createdAt - b.createdAt ||
        a.id - b.id,
    );
  }

  let chronologicalVersions = $derived(sortChronological(versions));
  let newestFirstVersions = $derived([...chronologicalVersions].reverse());
  let versionById = $derived(new Map(versions.map((v) => [v.id, v])));
  let chronoIndexById = $derived(
    new Map(chronologicalVersions.map((v, idx) => [v.id, idx])),
  );

  let orderedCards = $derived<CompareCardData[]>(
    (() => {
      if (clearedByUser || !payload) return [];
      const byId = new Map(payload.cards.map((c) => [c.version.id, c]));
      const out: CompareCardData[] = [];
      for (const id of cardOrder) {
        const found = byId.get(id);
        if (found) {
          out.push(found);
          byId.delete(id);
        }
      }
      for (const card of payload.cards) {
        if (byId.has(card.version.id)) {
          out.push(card);
        }
      }
      return out;
    })(),
  );

  let slotByVersionId = $derived(
    new Map(orderedCards.map((card) => [card.version.id, card.colorSlot])),
  );

  function getLoadedHunks(card: CompareCardData): number[] {
    const seen = new Set<number>();
    const result: number[] = [];
    for (const row of card.rows) {
      if (row.hunkIndex !== null && !seen.has(row.hunkIndex)) {
        seen.add(row.hunkIndex);
        result.push(row.hunkIndex);
      }
    }
    return result;
  }

  let activeCard = $derived(
    orderedCards.find((c) => c.version.id === activeCardId) ?? null,
  );
  let activeCardLoadedHunks = $derived(
    activeCard ? getLoadedHunks(activeCard) : [],
  );
  let activeCardHunk = $derived(
    activeCard
      ? (activeHunkByCard[activeCard.version.id] ?? activeCardLoadedHunks[0] ?? -1)
      : -1,
  );
  let activeCardHunkPos = $derived(activeCardLoadedHunks.indexOf(activeCardHunk));
  let activeCardHunkCount = $derived(activeCard?.hunkCount ?? 0);

  let visibleNavigableCardIds = $derived(
    maximizedId !== null && orderedCards.some((c) => c.version.id === maximizedId)
      ? [maximizedId]
      : orderedCards
          .filter((c) => !minimizedIds.includes(c.version.id))
          .map((c) => c.version.id),
  );

  $effect(() => {
    const cards = payload?.cards ?? [];
    const key = cards.map((c) => c.version.id).join(",");
    if (key !== lastSyncedPayloadKey) {
      lastSyncedPayloadKey = key;
      const incomingIds = cards.map((c) => c.version.id);
      selectedIds = incomingIds;
      cardOrder = incomingIds;
      clearedByUser = false;
      if (maximizedId !== null && !incomingIds.includes(maximizedId)) {
        maximizedId = null;
      }
    }
  });

  $effect(() => {
    if (orderedCards.length === 0) {
      activeCardId = null;
      return;
    }
    if (
      activeCardId === null ||
      !orderedCards.some((c) => c.version.id === activeCardId)
    ) {
      activeCardId = orderedCards[orderedCards.length - 1].version.id;
    }
  });

  let stageEmptyText = $derived.by(() => {
    if (loading && orderedCards.length === 0) {
      return "Loading version comparison…";
    }
    if (versions.length === 0) {
      return "No history saved for this file yet.";
    }
    if (versions.length === 1) {
      return "No earlier version yet. Changes made next will appear here.";
    }
    if (selectedIds.length === 1) {
      return "Select 1 more version from the left rail to compare.";
    }
    return "Select versions from the left rail to compare.";
  });

  function findStepVersionId(versionId: number, delta: -1 | 1): number | null {
    const curIdx = chronoIndexById.get(versionId);
    if (curIdx === undefined) return null;
    const occupied = new Set(orderedCards.map((c) => c.version.id));
    let idx = curIdx + delta;
    while (idx >= 0 && idx < chronologicalVersions.length) {
      const candidate = chronologicalVersions[idx].id;
      if (!occupied.has(candidate)) {
        return candidate;
      }
      idx += delta;
    }
    return null;
  }

  let railItems = $derived(
    newestFirstVersions.map((ver) => ({
      ver,
      isSelected: selectedIds.includes(ver.id),
      slot: slotByVersionId.get(ver.id),
      isDisabled: handleCheckboxDisabled(ver.id),
    })),
  );

  let cardViewItems = $derived(
    orderedCards.map((card) => {
      const loadedHunks = getLoadedHunks(card);
      const cardActiveHunk =
        activeHunkByCard[card.version.id] ?? loadedHunks[0] ?? -1;
      const remainingLines = Math.max(
        0,
        card.totalRows - (card.loadedOffset + card.rows.length),
      );
      const prevVersionId = findStepVersionId(card.version.id, -1);
      const nextVersionId = findStepVersionId(card.version.id, 1);
      return {
        card,
        cardActiveHunk,
        remainingLines,
        prevVersionId,
        nextVersionId,
      };
    }),
  );

  function rowClass(
    row: CompareLineCell,
    isActive: boolean,
    cardActiveHunk: number,
  ): (string | false)[] {
    return [
      "diff-line",
      row.kind === "insert" && "diff-add",
      row.kind === "delete" && "diff-del",
      isActive &&
        row.hunkIndex !== null &&
        row.hunkIndex === cardActiveHunk &&
        "hunk-active",
    ];
  }

  function spanClass(
    kind: CompareLineCell["kind"],
    changed: boolean,
  ): (string | false)[] {
    return [
      changed && kind === "insert" && "diff-word-add",
      changed && kind === "delete" && "diff-word-del",
    ];
  }

  function formatRelativeTime(epochSec: number): string {
    const diffSec = Math.max(0, Math.floor(Date.now() / 1000) - epochSec);
    if (diffSec < 45) return "just now";
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) return `${diffMin}m ago`;
    const diffHr = Math.floor(diffMin / 60);
    if (diffHr < 24) return `${diffHr}h ago`;
    const diffDay = Math.floor(diffHr / 24);
    if (diffDay < 7) return `${diffDay}d ago`;
    const date = new Date(epochSec * 1000);
    return date.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    });
  }

  function formatExactTimestamp(epochSec: number): string {
    const date = new Date(epochSec * 1000);
    const now = new Date();
    const sameDay =
      date.getFullYear() === now.getFullYear() &&
      date.getMonth() === now.getMonth() &&
      date.getDate() === now.getDate();
    const timePart = date.toLocaleTimeString(undefined, {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
    if (sameDay) return `Today ${timePart}`;
    const datePart = date.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    });
    return `${datePart} ${timePart}`;
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function selectSorted(ids: number[]): number[] {
    const order = new Map(chronologicalVersions.map((v, idx) => [v.id, idx]));
    return Array.from(new Set(ids))
      .filter((id) => order.has(id))
      .sort((a, b) => (order.get(a) ?? 0) - (order.get(b) ?? 0));
  }

  function commitSelection(ids: number[]): void {
    const next = ids.length > 0 ? Array.from(new Set(ids)) : [];
    clearedByUser = next.length === 0;
    selectedIds = next;
    cardOrder = next;
    onSelectVersions(next);
  }

  function handleVersionRowClick(versionId: number): void {
    const list = chronologicalVersions;
    const len = list.length;
    if (len === 0) return;
    if (len === 1) {
      commitSelection([list[0].id]);
      return;
    }
    const idx = list.findIndex((v) => v.id === versionId);
    if (idx === -1) return;
    if (idx === 0) {
      commitSelection([list[0].id, list[1].id]);
    } else if (idx === len - 1) {
      commitSelection([list[len - 2].id, list[len - 1].id]);
    } else {
      commitSelection([list[idx - 1].id, list[idx].id, list[idx + 1].id]);
    }
  }

  function handleCheckboxChange(versionId: number, checked: boolean): void {
    if (checked) {
      const next = selectSorted([...selectedIds, versionId]);
      if (versions.length >= MIN_SELECT && next.length < MIN_SELECT) {
        selectedIds = next;
        cardOrder = next;
        return;
      }
      clearedByUser = false;
      commitSelection(next);
      return;
    }
    if (versions.length >= MIN_SELECT && selectedIds.length === MIN_SELECT) {
      return;
    }
    const next = cardOrder.filter((id) => id !== versionId);
    if (versions.length >= MIN_SELECT && next.length < MIN_SELECT) {
      selectedIds = next;
      cardOrder = next;
      return;
    }
    commitSelection(next);
  }

  function handleSelectAllVersions(): void {
    if (chronologicalVersions.length < MIN_SELECT) return;
    clearedByUser = false;
    const allIds = chronologicalVersions.map((v) => v.id);
    commitSelection(allIds);
  }

  function handleClearSelectedVersions(): void {
    clearedByUser = true;
    selectedIds = [];
    cardOrder = [];
    minimizedIds = [];
    maximizedId = null;
    activeCardId = null;
    onSelectVersions([]);
  }

  function handleCheckboxDisabled(versionId: number): boolean {
    if (versions.length <= 1) return true;
    const isChecked = selectedIds.includes(versionId);
    if (isChecked) {
      return selectedIds.length <= MIN_SELECT;
    }
    return false;
  }

  function stepCardVersion(cardId: number, delta: -1 | 1): void {
    const targetId = findStepVersionId(cardId, delta);
    if (targetId === null) return;
    const nextOrder = cardOrder.map((id) => (id === cardId ? targetId : id));
    if (!sameWidth) {
      stripRef?.copyWidth(cardId, targetId);
    }
    activeCardId = targetId;
    minimizedIds = minimizedIds.map((id) => (id === cardId ? targetId : id));
    if (maximizedId === cardId) maximizedId = targetId;
    commitSelection(nextOrder);
  }

  function toggleMinimise(versionId: number): void {
    if (minimizedIds.includes(versionId)) {
      minimizedIds = minimizedIds.filter((id) => id !== versionId);
      activeCardId = versionId;
      return;
    }
    if (maximizedId === versionId) {
      maximizedId = null;
    }
    minimizedIds = [...minimizedIds, versionId];
    if (activeCardId === versionId) {
      const nextActive = orderedCards.find(
        (c) => c.version.id !== versionId && !minimizedIds.includes(c.version.id),
      );
      activeCardId = nextActive ? nextActive.version.id : activeCardId;
    }
  }

  function toggleMaximise(versionId: number): void {
    if (maximizedId === versionId) {
      maximizedId = null;
      return;
    }
    minimizedIds = minimizedIds.filter((id) => id !== versionId);
    maximizedId = versionId;
    activeCardId = versionId;
  }

  function closeCard(versionId: number): void {
    const remaining = orderedCards
      .filter((c) => c.version.id !== versionId)
      .map((c) => c.version.id);
    if (maximizedId === versionId) {
      maximizedId = null;
    }
    minimizedIds = minimizedIds.filter((id) => id !== versionId);
    if (remaining.length >= MIN_SELECT) {
      commitSelection(remaining);
    } else {
      clearedByUser = true;
      selectedIds = remaining;
      cardOrder = remaining;
      onSelectVersions([]);
    }
  }

  function handleReorder(nextIds: number[]): void {
    cardOrder = nextIds;
    selectedIds = nextIds;
    onReorderVersions?.(nextIds);
  }

  function prefersReducedMotion(): boolean {
    return (
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  }

  function jumpHunk(delta: 1 | -1): void {
    const card = activeCard;
    if (!card) return;

    const loadedHunks = getLoadedHunks(card);
    if (loadedHunks.length === 0) return;

    const currentHunk = activeHunkByCard[card.version.id];
    const currentPos =
      currentHunk !== undefined ? loadedHunks.indexOf(currentHunk) : 0;
    const nextPos =
      currentPos === -1
        ? delta > 0
          ? 0
          : loadedHunks.length - 1
        : (currentPos + delta + loadedHunks.length) % loadedHunks.length;
    const nextHunk = loadedHunks[nextPos];
    activeHunkByCard = { ...activeHunkByCard, [card.version.id]: nextHunk };

    const bodyEl = stripRef?.getScrollBody(card.version.id) ?? null;
    if (!bodyEl) return;
    const targetEl = bodyEl.querySelector<HTMLElement>(`[data-hunk="${nextHunk}"]`);
    if (!targetEl) return;

    const bodyRect = bodyEl.getBoundingClientRect();
    const rowRect = targetEl.getBoundingClientRect();
    const nextTop = Math.max(0, bodyEl.scrollTop + (rowRect.top - bodyRect.top) - 48);
    bodyEl.scrollTo({
      top: nextTop,
      behavior: prefersReducedMotion() ? "auto" : "smooth",
    });
  }

  function moveActiveCard(delta: -1 | 1): void {
    const ids = visibleNavigableCardIds;
    if (ids.length === 0) return;
    const currentIdx = activeCardId !== null ? ids.indexOf(activeCardId) : -1;
    const nextIdx =
      currentIdx === -1
        ? delta > 0
          ? 0
          : ids.length - 1
        : Math.min(ids.length - 1, Math.max(0, currentIdx + delta));
    const nextId = ids[nextIdx];
    activeCardId = nextId;
    stripRef?.focusItem(nextId);
  }

  function getFocusableElements(container: HTMLElement | null): HTMLElement[] {
    if (!container) return [];
    const selector =
      'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
    return Array.from(container.querySelectorAll<HTMLElement>(selector)).filter(
      (el) => el.getClientRects().length > 0,
    );
  }

  function trapModalTab(event: KeyboardEvent): void {
    const dialog = restoreTarget ? restoreDialogEl : deleteDialogEl;
    const focusables = getFocusableElements(dialog);
    if (focusables.length === 0) {
      event.preventDefault();
      return;
    }
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!active || !dialog?.contains(active)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
      return;
    }
    if (event.shiftKey && active === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && active === last) {
      event.preventDefault();
      first.focus();
    }
  }

  async function restoreTriggerFocus(): Promise<void> {
    const el = lastTriggerEl;
    lastTriggerEl = null;
    await tick();
    if (el?.isConnected) {
      el.focus();
    }
  }

  async function openRestoreModal(
    version: VersionMeta,
    event: MouseEvent,
  ): Promise<void> {
    lastTriggerEl = event.currentTarget as HTMLElement;
    restoreTarget = version;
    await tick();
    restoreCancelEl?.focus();
  }

  function closeRestoreModal(): void {
    restoreTarget = null;
    void restoreTriggerFocus();
  }

  function confirmRestore(): void {
    if (!restoreTarget) return;
    const targetId = restoreTarget.id;
    const expectedHash = payload?.diskHash ?? null;
    restoreTarget = null;
    void restoreTriggerFocus();
    onRestore(targetId, expectedHash);
  }

  async function openDeleteModal(event: MouseEvent): Promise<void> {
    lastTriggerEl = event.currentTarget as HTMLElement;
    deleteModalOpen = true;
    await tick();
    deleteCancelEl?.focus();
  }

  function closeDeleteModal(): void {
    deleteModalOpen = false;
    void restoreTriggerFocus();
  }

  function confirmDeleteHistory(): void {
    deleteModalOpen = false;
    void restoreTriggerFocus();
    onDeleteFileHistory();
  }

  function getDotColor(versionId: number | null): string | null {
    if (versionId === null) return null;
    const slot = slotByVersionId.get(versionId);
    if (slot !== undefined) return `var(--slot-${slot})`;
    return "var(--dot-older)";
  }

  function getDotLabel(versionId: number | null): string {
    if (versionId === null) return "";
    const meta = versionById.get(versionId);
    if (meta) return `Introduced in v${meta.versionNumber}`;
    return "Introduced in an earlier version";
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    if (target.isContentEditable) return true;
    const tag = target.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
  }

  function isResizeSliderTarget(target: EventTarget | null): boolean {
    return target instanceof Element && target.closest('[role="slider"]') !== null;
  }

  function rowSign(row: CompareLineCell): string {
    if (row.kind === "insert") return "+";
    if (row.kind === "delete") return "-";
    return " ";
  }

  function handleWindowKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (restoreTarget) {
        closeRestoreModal();
      } else if (deleteModalOpen) {
        closeDeleteModal();
      } else {
        onClose();
      }
      return;
    }

    if (restoreTarget || deleteModalOpen) {
      if (event.key === "Tab") {
        trapModalTab(event);
      }
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (isEditableTarget(event.target) || isResizeSliderTarget(event.target)) {
      return;
    }

    if (event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      moveActiveCard(-1);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      event.stopPropagation();
      moveActiveCard(1);
    } else if (event.key === "n") {
      event.preventDefault();
      event.stopPropagation();
      jumpHunk(1);
    } else if (event.key === "p") {
      event.preventDefault();
      event.stopPropagation();
      jumpHunk(-1);
    }
  }

  onMount(() => {
    document.addEventListener("keydown", handleWindowKeydown, true);
    return () => {
      document.removeEventListener("keydown", handleWindowKeydown, true);
    };
  });
</script>

<div class="compare-root" role="region" aria-label="Compare versions">
  <!-- Single 52px top bar: Same width, Scroll sync, change arrows, Back -->
  <header
    class={["compare-topbar", { "win-controls-bar": IS_WINDOWS }]}
    data-tauri-drag-region
  >
    <div class="topbar-controls">
      <ToolbarToggle
        label="Same width"
        pressed={sameWidth}
        onToggle={(next) => (sameWidth = next)}
      />

      <ToolbarToggle
        label="Scroll sync"
        ariaLabel="Toggle vertical scroll sync"
        pressed={scrollSync}
        onToggle={(next) => (scrollSync = next)}
      />

      <div class="hunk-nav">
        <button
          type="button"
          class="icon-btn"
          aria-label="Previous change (p)"
          data-tooltip
          disabled={activeCardLoadedHunks.length === 0}
          onclick={() => jumpHunk(-1)}
        >
          <ChevronUp size={16} strokeWidth={1.75} aria-hidden="true" />
        </button>
        <span class="hunk-status">
          {#if activeCard && activeCardLoadedHunks.length > 0}
            {activeCardHunkPos >= 0 ? activeCardHunkPos + 1 : 1}/{activeCardLoadedHunks.length}{#if activeCard.hasMore && activeCardHunkCount > activeCardLoadedHunks.length}+{/if}
          {:else if activeCard && activeCardHunkCount > 0}
            0 loaded
          {:else if activeCard}
            0 changes
          {:else}
            —
          {/if}
        </span>
        <button
          type="button"
          class="icon-btn"
          aria-label="Next change (n)"
          data-tooltip
          disabled={activeCardLoadedHunks.length === 0}
          onclick={() => jumpHunk(1)}
        >
          <ChevronDown size={16} strokeWidth={1.75} aria-hidden="true" />
        </button>
      </div>

      {#if loading && orderedCards.length > 0}
        <span class="toolbar-loading">Updating…</span>
      {/if}
    </div>

    <div class="topbar-drag-spacer" data-tauri-drag-region></div>

    <button
      type="button"
      class="btn"
      onclick={onClose}
      aria-label="Back (Esc)"
      data-tooltip
    >
      Back
    </button>

    {#if IS_WINDOWS}
      <WindowControls />
    {/if}
  </header>

  {#if banner}
    <div class="compare-banner-strip" role="status">
      <span>{banner}</span>
      {#if onDismissBanner}
        <button type="button" class="btn btn-compact" onclick={onDismissBanner}>
          Dismiss
        </button>
      {/if}
    </div>
  {/if}

  <div class="compare-body">
    <!-- Left narrow history rail -->
    <aside class="history-rail" aria-label="Version history">
      <div class="rail-header">
        <div class="rail-title-group">
          <History size={16} strokeWidth={1.75} aria-hidden="true" />
          <span class="rail-filename truncate">{fileName}</span>
        </div>
        <button
          type="button"
          class="icon-btn"
          aria-label="Delete file history"
          data-tooltip
          disabled={versions.length === 0}
          onclick={(e) => void openDeleteModal(e)}
        >
          <Trash2 size={16} strokeWidth={1.75} aria-hidden="true" />
        </button>
      </div>

      <div class="rail-notices">
        {#if !historyHealthy}
          <div class="rail-alert rail-alert-error" role="alert">
            <TriangleAlert size={14} strokeWidth={1.75} aria-hidden="true" />
            <div class="rail-alert-body">
              <strong>History unavailable</strong>
              <span>
                {historyError ?? "Files are still readable, but version history could not be loaded."}
              </span>
            </div>
          </div>
        {/if}

        <p class="rail-notice">
          <Info size={14} strokeWidth={1.75} aria-hidden="true" />
          <span>Changes made while the app is closed appear as one version at next launch.</span>
        </p>

        {#if likelyRenamed}
          <p class="rail-notice">
            <Info size={14} strokeWidth={1.75} aria-hidden="true" />
            <span>Renamed files are tracked as new files.</span>
          </p>
        {/if}

        {#if fileMissing}
          <p class="rail-notice rail-notice-warn">
            <TriangleAlert size={14} strokeWidth={1.75} aria-hidden="true" />
            <span>File deleted on disk. History is kept.</span>
          </p>
        {/if}
      </div>

      <div class="rail-list-header">
        <span class="rail-section-label">Versions ({versions.length})</span>
        {#if versions.length >= MIN_SELECT}
          <div class="rail-bulk-actions">
            <button
              type="button"
              class="rail-bulk-btn"
              onclick={handleSelectAllVersions}
              disabled={selectedIds.length === versions.length}
            >
              Select all
            </button>
            <button
              type="button"
              class="rail-bulk-btn"
              onclick={handleClearSelectedVersions}
              disabled={selectedIds.length === 0 && clearedByUser}
            >
              Clear
            </button>
          </div>
        {/if}
      </div>

      <div class="rail-list" role="list">
        {#if versions.length === 0}
          <p class="rail-empty">No history saved yet.</p>
        {:else}
          {#if versions.length === 1}
            <p class="rail-single-note">No earlier version yet</p>
          {/if}
          {#each railItems as item (item.ver.id)}
            <div
              class={["version-row", item.isSelected && "selected"]}
              role="listitem"
            >
              <input
                type="checkbox"
                class="version-checkbox"
                checked={item.isSelected}
                disabled={item.isDisabled}
                aria-label={`Include v${item.ver.versionNumber} in comparison`}
                onchange={(e) => {
                  e.stopPropagation();
                  handleCheckboxChange(
                    item.ver.id,
                    (e.currentTarget as HTMLInputElement).checked,
                  );
                }}
              />
              <button
                type="button"
                class="version-row-btn"
                onclick={() => handleVersionRowClick(item.ver.id)}
              >
                <div class="version-row-top">
                  <span class="version-id">
                    {#if item.slot !== undefined}
                      <span
                        class="version-dot"
                        style:background={`var(--slot-${item.slot})`}
                        aria-hidden="true"
                      ></span>
                    {/if}
                    <span class="version-num">v{item.ver.versionNumber}</span>
                    {#if item.ver.isCurrent}
                      <span class="version-current">current</span>
                    {/if}
                  </span>
                  <span class="version-time">{formatRelativeTime(item.ver.createdAt)}</span>
                </div>
                <div class="version-row-meta">
                  <span class="source-badge">{item.ver.source}</span>
                  <span class="version-delta">
                    <span class="delta-add">+{item.ver.addedLines}</span>
                    <span class="delta-del">-{item.ver.removedLines}</span>
                  </span>
                </div>
              </button>
            </div>
          {/each}
        {/if}
      </div>
    </aside>

    <!-- Full-height horizontally scrolling tiled card strip -->
    <TiledStrip
      bind:this={stripRef}
      items={cardViewItems}
      getId={(view) => view.card.version.id}
      storageKey="compare-widths-v1"
      singleFill={false}
      {sameWidth}
      onSameWidthChange={(next) => (sameWidth = next)}
      activeId={activeCardId}
      onFocusItem={(id) => (activeCardId = id)}
      {minimizedIds}
      onToggleMinimize={toggleMinimise}
      {maximizedId}
      {scrollSync}
      minWidth={MIN_CARD_WIDTH}
      defaultWidth={DEFAULT_CARD_WIDTH}
      maxWidth={MAX_DRAG_CARD_WIDTH}
      emptyText={stageEmptyText}
      getAccent={(view) => `var(--slot-${view.card.colorSlot})`}
      getMinimizedLabel={(view) => `Expand v${view.card.version.versionNumber}`}
      ariaLabel="Version comparison cards"
      onReorder={handleReorder}
    >
      {#snippet minimizedContent({ item: view })}
        <span
          class="version-dot"
          style:background={`var(--slot-${view.card.colorSlot})`}
          aria-hidden="true"
        ></span>
        <span class="minimized-label">v{view.card.version.versionNumber}</span>
      {/snippet}

      {#snippet header({
        item: view,
        isActive,
        isMaximized,
        canReorder,
        startDragReorder,
        moveDragReorder,
        endDragReorder,
        handleGripKeydown,
      })}
        <header class={["card-header", isActive && "is-active"]}>
          <div class="card-toolbar-row">
            <button
              type="button"
              class="icon-btn icon-btn-sm drag-grip"
              aria-label={`Reorder v${view.card.version.versionNumber} (drag or Alt+Arrow)`}
              data-tooltip
              disabled={!canReorder}
              onpointerdown={startDragReorder}
              onpointermove={moveDragReorder}
              onpointerup={endDragReorder}
              onpointercancel={endDragReorder}
              onkeydown={handleGripKeydown}
            >
              <GripVertical size={16} strokeWidth={1.75} aria-hidden="true" />
            </button>

            <button
              type="button"
              class="icon-btn icon-btn-sm"
              aria-label={`Previous version for v${view.card.version.versionNumber}`}
              data-tooltip
              disabled={loading || view.prevVersionId === null}
              onclick={() => stepCardVersion(view.card.version.id, -1)}
            >
              <ChevronLeft size={16} strokeWidth={1.75} aria-hidden="true" />
            </button>

            <button
              type="button"
              class="icon-btn icon-btn-sm"
              aria-label={`Next version for v${view.card.version.versionNumber}`}
              data-tooltip
              disabled={loading || view.nextVersionId === null}
              onclick={() => stepCardVersion(view.card.version.id, 1)}
            >
              <ChevronRight size={16} strokeWidth={1.75} aria-hidden="true" />
            </button>

            <div class="card-title-group">
              <span
                class="version-dot"
                style:background={`var(--slot-${view.card.colorSlot})`}
                aria-hidden="true"
              ></span>
              <span class="card-summary truncate">
                v{view.card.version.versionNumber} · {formatExactTimestamp(view.card.version.createdAt)} · {view.card.version.source}
              </span>
            </div>
          </div>

          <div class="card-toolbar-sub">
            <div class="card-stats">
              {#if view.card.baseVersionId !== null}
                <span class="version-delta">
                  <span class="delta-add">+{view.card.addedLines}</span>
                  <span class="delta-del">-{view.card.removedLines}</span>
                </span>
              {:else}
                <span class="card-base-label">Baseline</span>
              {/if}
            </div>

            <div class="card-window-actions">
              <button
                type="button"
                class="btn btn-restore"
                disabled={loading || (view.card.version.isCurrent && !fileMissing)}
                aria-label={view.card.version.isCurrent && !fileMissing
                  ? `v${view.card.version.versionNumber} is already on disk`
                  : `Restore v${view.card.version.versionNumber}`}
                data-tooltip
                onclick={(e) => void openRestoreModal(view.card.version, e)}
              >
                <RotateCcw size={13} strokeWidth={1.75} aria-hidden="true" />
                <span>{view.card.version.isCurrent && !fileMissing ? "Current" : "Restore"}</span>
              </button>

              <button
                type="button"
                class="icon-btn"
                aria-label={`Minimise v${view.card.version.versionNumber}`}
                data-tooltip
                onclick={() => toggleMinimise(view.card.version.id)}
              >
                <Minus size={16} strokeWidth={1.75} aria-hidden="true" />
              </button>

              <button
                type="button"
                class="icon-btn"
                aria-label={isMaximized
                  ? `Restore v${view.card.version.versionNumber} size`
                  : `Maximise v${view.card.version.versionNumber}`}
                data-tooltip
                onclick={() => toggleMaximise(view.card.version.id)}
              >
                {#if isMaximized}
                  <Minimize2 size={16} strokeWidth={1.75} aria-hidden="true" />
                {:else}
                  <Maximize2 size={16} strokeWidth={1.75} aria-hidden="true" />
                {/if}
              </button>

              <button
                type="button"
                class="icon-btn"
                aria-label={`Close v${view.card.version.versionNumber}`}
                data-tooltip
                onclick={() => closeCard(view.card.version.id)}
              >
                <X size={16} strokeWidth={1.75} aria-hidden="true" />
              </button>
            </div>
          </div>
        </header>
      {/snippet}

      {#snippet body({ item: view, isActive, isInRenderWindow, attachScrollBody })}
        <div
          class="card-body"
          {@attach attachScrollBody(view.card.version.id)}
        >
          {#if !isInRenderWindow}
            <div class="card-body-placeholder" aria-hidden="true"></div>
          {:else}
          {#each view.card.rows as row, rowIdx (`${view.card.version.id}-${view.card.loadedOffset + rowIdx}`)}
            <div
              class={rowClass(row, isActive, view.cardActiveHunk)}
              data-hunk={row.hunkIndex !== null ? String(row.hunkIndex) : undefined}
            >
              <span class="gutter-dot-slot">
                {#if getDotColor(row.introducedByVersionId)}
                  <span
                    class="gutter-dot"
                    style:background={getDotColor(row.introducedByVersionId)}
                    aria-label={getDotLabel(row.introducedByVersionId)}
                    data-tooltip
                  ></span>
                {/if}
              </span>
              <span class="diff-lineno">{row.lineNo ?? ""}</span>
              <span class="diff-sign">{rowSign(row)}</span>
              <span class="diff-text">{#if row.spans.length > 0}{#each row.spans as span}<span class={spanClass(row.kind, span.changed)}>{span.text}</span>{/each}{:else}{row.text}{/if}</span>
            </div>
          {/each}

          {#if view.card.hasMore}
            <div class="card-load-more">
              <span class="load-more-meta">
                Showing {view.card.loadedOffset + view.card.rows.length} of {view.card.totalRows} lines
              </span>
              <button
                type="button"
                class="btn btn-compact"
                disabled={loading}
                onclick={() =>
                  onLoadMore(
                    view.card.version.id,
                    view.card.loadedOffset + view.card.rows.length,
                  )}
              >
                Load more lines ({view.remainingLines} left)
              </button>
            </div>
          {/if}
          {/if}
        </div>
      {/snippet}
    </TiledStrip>
  </div>

  <!-- Restore confirm modal -->
  {#if restoreTarget}
    <div
      class="modal-backdrop"
      role="presentation"
      onclick={(e) => {
        if (e.target === e.currentTarget) closeRestoreModal();
      }}
    >
      <div
        class="confirm-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="restore-dialog-title"
        bind:this={restoreDialogEl}
      >
        <h2 id="restore-dialog-title" class="dialog-title">
          Restore v{restoreTarget.versionNumber}?
        </h2>
        <p class="dialog-copy">
          Replace <strong>{fileName}</strong> with the snapshot from
          {formatExactTimestamp(restoreTarget.createdAt)} ({restoreTarget.source},
          {formatBytes(restoreTarget.byteLen)}).
        </p>

        {#if fileMissing}
          <div class="dialog-callout dialog-callout-warn" role="alert">
            <TriangleAlert size={16} strokeWidth={1.75} aria-hidden="true" />
            <span>This file was deleted on disk. Restoring will recreate it.</span>
          </div>
        {/if}

        {#if !historyEnabled || !historyHealthy}
          <div class="dialog-callout dialog-callout-warn" role="alert">
            <TriangleAlert size={16} strokeWidth={1.75} aria-hidden="true" />
            <span>
              History is off (or unavailable) — there is no backup copy of the current file.
            </span>
          </div>
        {:else if !fileMissing}
          <div class="dialog-callout">
            <Info size={16} strokeWidth={1.75} aria-hidden="true" />
            <span>The current file content will be saved to history before restoring.</span>
          </div>
        {/if}

        <div class="dialog-actions">
          <button
            type="button"
            class="btn"
            bind:this={restoreCancelEl}
            onclick={closeRestoreModal}
          >
            Cancel
          </button>
          <button
            type="button"
            class="btn btn-primary"
            onclick={confirmRestore}
          >
            Restore v{restoreTarget.versionNumber}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <!-- Delete file history confirm modal -->
  {#if deleteModalOpen}
    <div
      class="modal-backdrop"
      role="presentation"
      onclick={(e) => {
        if (e.target === e.currentTarget) closeDeleteModal();
      }}
    >
      <div
        class="confirm-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="delete-history-title"
        bind:this={deleteDialogEl}
      >
        <h2 id="delete-history-title" class="dialog-title">
          Delete history for {fileName}?
        </h2>
        <p class="dialog-copy">
          This permanently removes all {versions.length} saved
          {versions.length === 1 ? "version" : "versions"} for this file. Old versions may
          contain secrets or sensitive text that you want purged.
        </p>
        <div class="dialog-callout dialog-callout-warn">
          <TriangleAlert size={16} strokeWidth={1.75} aria-hidden="true" />
          <span>This cannot be undone. The current file on disk will not be changed.</span>
        </div>
        <div class="dialog-actions">
          <button
            type="button"
            class="btn"
            bind:this={deleteCancelEl}
            onclick={closeDeleteModal}
          >
            Cancel
          </button>
          <button
            type="button"
            class="btn btn-danger"
            onclick={confirmDeleteHistory}
          >
            Delete history
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .compare-root {
    --slot-0: #0a5fd1;
    --slot-1: #7c3aed;
    --slot-2: #c2410c;
    --slot-3: #0f766e;
    --slot-4: #be185d;
    --dot-older: #8e8e96;
    --danger: #b91c1c;
    --danger-fg: #ffffff;
    --warn-border: #c2410c;
    --warn-bg: #fff3eb;

    flex: 1;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
  }

  :global(html[data-theme="dark"]) .compare-root {
    --slot-0: #7ab0ff;
    --slot-1: #b794f4;
    --slot-2: #fdba74;
    --slot-3: #5eead4;
    --slot-4: #f9a8d4;
    --dot-older: #6e6e77;
    --danger: #f87171;
    --danger-fg: #1e1e20;
    --warn-border: #fdba74;
    --warn-bg: #35271d;
  }

  @media (prefers-color-scheme: dark) {
    :global(html[data-theme="system"]) .compare-root {
      --slot-0: #7ab0ff;
      --slot-1: #b794f4;
      --slot-2: #fdba74;
      --slot-3: #5eead4;
      --slot-4: #f9a8d4;
      --dot-older: #6e6e77;
      --danger: #f87171;
      --danger-fg: #1e1e20;
      --warn-border: #fdba74;
      --warn-bg: #35271d;
    }
  }

  .truncate {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* Single 52px top bar (Same width, Scroll sync, change arrows, Back) */
  .compare-topbar {
    height: 52px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 16px 0 84px;
    background: var(--sidebar);
    border-bottom: 1px solid var(--line);
  }

  .compare-topbar.win-controls-bar {
    padding-left: 16px;
  }

  .topbar-controls {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-shrink: 0;
  }

  .topbar-drag-spacer {
    flex: 1;
    height: 100%;
    min-width: 16px;
  }

  .hunk-nav {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding-left: 8px;
    border-left: 1px solid var(--line);
  }

  .hunk-status {
    min-width: 56px;
    text-align: center;
    font-family: var(--mono-font);
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }

  .toolbar-loading {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }

  .compare-banner-strip {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    color: var(--text);
    font-size: 13px;
  }

  .compare-body {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  /* Left history rail */
  .history-rail {
    width: 230px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--list);
    border-right: 1px solid var(--line);
  }

  .rail-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 8px 8px 12px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }

  .rail-title-group {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
    color: var(--text);
    font-weight: 600;
  }

  .rail-filename {
    min-width: 0;
  }

  .rail-notices {
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }

  .rail-notice {
    margin: 0;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 11px;
    line-height: 1.4;
    color: var(--muted);
  }

  .rail-notice :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
  }

  .rail-notice-warn {
    color: var(--text);
    padding: 8px;
    border-radius: 6px;
    border: 1px solid var(--warn-border);
    background: var(--warn-bg);
  }

  .rail-alert {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px;
    border-radius: 6px;
    font-size: 11px;
    line-height: 1.4;
  }

  .rail-alert :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
  }

  .rail-alert-error {
    border: 1px solid var(--danger);
    background: color-mix(in srgb, var(--danger) 10%, var(--reader));
    color: var(--text);
  }

  .rail-alert-body {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .rail-list-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px 4px;
    flex-shrink: 0;
  }

  .rail-section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }

  .rail-bulk-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .rail-bulk-btn {
    appearance: none;
    border: 1px solid var(--line);
    border-radius: 4px;
    background: transparent;
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 11px;
    padding: 2px 6px;
    cursor: pointer;
  }

  .rail-bulk-btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .rail-bulk-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .card-body-placeholder {
    height: 100%;
    min-height: 120px;
  }

  .rail-hint {
    font-size: 11px;
    color: var(--muted);
  }

  .rail-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .rail-empty,
  .rail-single-note {
    margin: 4px 4px 8px;
    font-size: 12px;
    color: var(--muted);
  }

  .version-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid transparent;
  }

  .version-row:hover {
    background: var(--selected);
  }

  .version-row.selected {
    background: var(--selected);
    border-color: var(--line);
  }

  .version-checkbox {
    margin: 0;
    flex-shrink: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .version-checkbox:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }

  .version-row-btn {
    appearance: none;
    border: 0;
    background: transparent;
    color: inherit;
    font-family: inherit;
    padding: 4px 0;
    min-width: 0;
    flex: 1;
    text-align: left;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border-radius: 4px;
  }

  .version-row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .version-id {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .version-num {
    font-weight: 600;
    font-family: var(--mono-font);
    font-size: 12px;
  }

  .version-current {
    font-size: 11px;
    color: var(--muted);
  }

  .version-time {
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .version-row-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .version-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .source-badge {
    font-size: 11px;
    line-height: 1.3;
    padding: 0 4px;
    border-radius: 4px;
    border: 1px solid var(--line);
    color: var(--muted);
    background: var(--reader);
    white-space: nowrap;
  }

  .version-delta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--mono-font);
    font-size: 11px;
    white-space: nowrap;
  }

  .delta-add {
    color: var(--text);
    background: var(--diff-add);
    padding: 0 4px;
    border-radius: 4px;
  }

  .delta-del {
    color: var(--text);
    background: var(--diff-del);
    padding: 0 4px;
    border-radius: 4px;
  }

  /* Buttons */
  .icon-btn {
    appearance: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-btn-sm {
    width: 28px;
    height: 28px;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
    color: var(--text);
  }

  .icon-btn:active:not(:disabled) {
    opacity: 0.72;
  }

  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .drag-grip {
    cursor: grab;
    touch-action: none;
  }

  .drag-grip:active:not(:disabled) {
    cursor: grabbing;
  }

  .btn {
    appearance: none;
    border: 1px solid var(--line);
    background: var(--sidebar);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    font-weight: 500;
    padding: 4px 12px;
    border-radius: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .btn:hover:not(:disabled) {
    background: var(--selected);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .btn-compact {
    font-size: 12px;
    padding: 4px 8px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .btn-restore {
    font-size: 11px;
    padding: 2px 8px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .btn-active {
    background: var(--selected);
    border-color: var(--accent);
    color: var(--text);
  }

  .btn-primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #ffffff;
  }

  :global(html[data-theme="dark"]) .btn-primary {
    color: #1e1e20;
  }

  @media (prefers-color-scheme: dark) {
    :global(html[data-theme="system"]) .btn-primary {
      color: #1e1e20;
    }
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent);
    opacity: 0.9;
  }

  .btn-danger {
    background: var(--danger);
    border-color: var(--danger);
    color: var(--danger-fg);
  }

  .btn-danger:hover:not(:disabled) {
    background: var(--danger);
    opacity: 0.9;
  }

  .minimized-label {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
  }

  .card-header {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--card-accent) 6%, var(--list));
    flex-shrink: 0;
  }

  .card-header.is-active {
    background: color-mix(in srgb, var(--card-accent) 11%, var(--list));
  }

  .card-toolbar-row {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
  }

  .card-title-group {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    padding-left: 4px;
  }

  .card-summary {
    font-family: var(--mono-font);
    font-size: 11px;
    font-weight: 600;
    color: var(--text);
    min-width: 0;
  }

  .card-toolbar-sub {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-left: 4px;
  }

  .card-stats {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .card-base-label {
    font-size: 11px;
    color: var(--muted);
  }

  .card-window-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  /* Diff lines (plain text, wrapped so horizontal swipe always scrolls the strip) */
  .card-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    overscroll-behavior-x: auto;
    padding: 8px 0 16px;
    font-family: var(--mono-font);
    font-size: 12px;
    line-height: 1.55;
    background: var(--reader);
  }

  .diff-line {
    display: flex;
    align-items: flex-start;
    gap: 4px;
    padding: 0 12px 0 8px;
    min-height: 1.55em;
    border-left: 2px solid transparent;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
  }

  .diff-line.diff-add {
    background: var(--diff-add);
  }

  .diff-line.diff-del {
    background: var(--diff-del);
  }

  .diff-line.hunk-active {
    border-left-color: var(--card-accent);
  }

  .gutter-dot-slot {
    width: 12px;
    height: 1.55em;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .gutter-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .diff-lineno {
    width: 32px;
    flex-shrink: 0;
    text-align: right;
    color: var(--muted);
    user-select: none;
    font-size: 11px;
  }

  .diff-sign {
    width: 12px;
    flex-shrink: 0;
    text-align: center;
    user-select: none;
    color: var(--text);
    font-weight: 600;
  }

  .diff-text {
    flex: 1;
    min-width: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
  }

  .diff-word-add {
    background: var(--diff-add-word);
    border-radius: 2px;
  }

  .diff-word-del {
    background: var(--diff-del-word);
    border-radius: 2px;
  }

  .card-load-more {
    margin: 12px 12px 0;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    font-family: var(--ui-font);
  }

  .load-more-meta {
    font-size: 12px;
    color: var(--muted);
  }

  /* Confirm modals (10px radius) */
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: rgba(0, 0, 0, 0.28);
  }

  .confirm-dialog {
    width: 100%;
    max-width: 440px;
    background: var(--reader);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .dialog-title {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text);
  }

  .dialog-copy {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--muted);
  }

  .dialog-callout {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--list);
    font-size: 12px;
    line-height: 1.45;
    color: var(--text);
  }

  .dialog-callout :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
  }

  .dialog-callout-warn {
    border-color: var(--warn-border);
    background: var(--warn-bg);
  }

  .dialog-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 4px;
  }
</style>
