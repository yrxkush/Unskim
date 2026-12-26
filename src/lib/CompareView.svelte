<script lang="ts">
  import { onMount, tick } from "svelte";
  import ArrowUpDown from "@lucide/svelte/icons/arrow-up-down";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import Equal from "@lucide/svelte/icons/equal";
  import History from "@lucide/svelte/icons/history";
  import Info from "@lucide/svelte/icons/info";
  import Maximize2 from "@lucide/svelte/icons/maximize-2";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import Minus from "@lucide/svelte/icons/minus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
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
    versions: VersionMeta[];
    payload: ComparePayload | null;
    loading: boolean;
    onSelectVersions: (versionIds: number[]) => void;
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
    versions,
    payload,
    loading,
    onSelectVersions,
    onLoadMore,
    onRestore,
    onDeleteFileHistory,
    onClose,
  }: Props = $props();

  const MIN_CARD_WIDTH = 280;
  const MAX_CARD_WIDTH = 720;
  const DEFAULT_CARD_WIDTH = 320;
  const MAX_DRAG_CARD_WIDTH = 960;
  const MIN_CARD_HEIGHT = 260;
  const MAX_CARD_HEIGHT = 900;
  const DEFAULT_CARD_HEIGHT = 520;
  const MIN_SELECT = 2;
  const MAX_SELECT = 5;

  let sharedWidth = $state(DEFAULT_CARD_WIDTH);
  let sharedHeight = $state(DEFAULT_CARD_HEIGHT);
  let customWidths = $state<Record<number, number>>({});
  let customHeights = $state<Record<number, number>>({});
  let minimizedIds = $state<number[]>([]);
  let maximizedId = $state<number | null>(null);
  let scrollSync = $state(true);

  let selectedIds = $state<number[]>([]);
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

  let resizeState = $state<{
    cardId: number;
    axis: "width" | "height";
    startPos: number;
    startSize: number;
  } | null>(null);

  // Non-reactive DOM refs and scroll-sync guard to avoid feedback loops.
  const cardBodyEls = new Map<number, HTMLDivElement>();
  const cardEls = new Map<number, HTMLElement>();
  let lastSyncedPayloadKey = "";
  let syncSourceId: number | null = null;
  let syncTimer: ReturnType<typeof setTimeout> | null = null;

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

  let orderedCards = $derived<CompareCardData[]>(
    clearedByUser || !payload
      ? []
      : [...payload.cards].sort(
          (a, b) =>
            a.version.versionNumber - b.version.versionNumber ||
            a.version.createdAt - b.version.createdAt ||
            a.version.id - b.version.id,
        ),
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
      selectedIds = cards.map((c) => c.version.id);
      clearedByUser = false;
      if (maximizedId !== null && !cards.some((c) => c.version.id === maximizedId)) {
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
      const isMinimized = minimizedIds.includes(card.version.id);
      const isMaximized = maximizedId === card.version.id;
      const isHiddenByMax = maximizedId !== null && !isMaximized;
      const isActive = activeCardId === card.version.id;
      const cardWidth = getCardWidth(card.version.id);
      const cardHeight = getCardHeight(card.version.id);
      const loadedHunks = getLoadedHunks(card);
      const cardActiveHunk =
        activeHunkByCard[card.version.id] ?? loadedHunks[0] ?? -1;
      const remainingLines = Math.max(
        0,
        card.totalRows - (card.loadedOffset + card.rows.length),
      );
      return {
        card,
        isMinimized,
        isMaximized,
        isHiddenByMax,
        isActive,
        cardWidth,
        cardHeight,
        cardActiveHunk,
        remainingLines,
      };
    }),
  );

  function rowClass(row: CompareLineCell, isActive: boolean, cardActiveHunk: number): (string | false)[] {
    return [
      "diff-line",
      row.kind === "insert" && "diff-add",
      row.kind === "delete" && "diff-del",
      isActive && row.hunkIndex !== null && row.hunkIndex === cardActiveHunk && "hunk-active",
    ];
  }

  function spanClass(kind: CompareLineCell["kind"], changed: boolean): (string | false)[] {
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
    });
    if (sameDay) return `Today, ${timePart}`;
    const datePart = date.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    });
    return `${datePart}, ${timePart}`;
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function getCardWidth(versionId: number): number {
    return customWidths[versionId] ?? sharedWidth;
  }

  function getCardHeight(versionId: number): number {
    return customHeights[versionId] ?? sharedHeight;
  }

  function selectSorted(ids: number[]): number[] {
    const order = new Map(chronologicalVersions.map((v, idx) => [v.id, idx]));
    return Array.from(new Set(ids))
      .filter((id) => order.has(id))
      .sort((a, b) => (order.get(a) ?? 0) - (order.get(b) ?? 0));
  }

  function commitSelection(ids: number[]): void {
    const next = selectSorted(ids);
    clearedByUser = next.length === 0;
    selectedIds = next;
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
      if (selectedIds.length >= MAX_SELECT && !selectedIds.includes(versionId)) {
        return;
      }
      const next = selectSorted([...selectedIds, versionId]);
      if (versions.length >= MIN_SELECT && next.length < MIN_SELECT) {
        selectedIds = next;
        return;
      }
      commitSelection(next);
      return;
    }
    if (versions.length >= MIN_SELECT && selectedIds.length === MIN_SELECT) {
      return;
    }
    const next = selectedIds.filter((id) => id !== versionId);
    if (versions.length >= MIN_SELECT && next.length < MIN_SELECT) {
      selectedIds = next;
      return;
    }
    commitSelection(next);
  }

  function handleCheckboxDisabled(versionId: number): boolean {
    if (versions.length <= 1) return true;
    const isChecked = selectedIds.includes(versionId);
    if (isChecked) {
      return selectedIds.length === MIN_SELECT;
    }
    return selectedIds.length >= MAX_SELECT;
  }

  function handleSharedWidthInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const next = Math.min(
      MAX_CARD_WIDTH,
      Math.max(MIN_CARD_WIDTH, Number(target.value)),
    );
    sharedWidth = next;
    customWidths = {};
  }

  function handleSharedHeightInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const next = Math.min(
      MAX_CARD_HEIGHT,
      Math.max(MIN_CARD_HEIGHT, Number(target.value)),
    );
    sharedHeight = next;
    customHeights = {};
  }

  function equaliseWidths(): void {
    customWidths = {};
  }

  function resetLayout(): void {
    sharedWidth = DEFAULT_CARD_WIDTH;
    sharedHeight = DEFAULT_CARD_HEIGHT;
    customWidths = {};
    customHeights = {};
    minimizedIds = [];
    maximizedId = null;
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
      selectedIds = [];
      onSelectVersions([]);
    }
  }

  function attachCardBody(versionId: number) {
    return (node: HTMLDivElement) => {
      cardBodyEls.set(versionId, node);
      const onIntent = () => handleCardUserScrollIntent(versionId);
      node.addEventListener("wheel", onIntent, { passive: true });
      node.addEventListener("pointerdown", onIntent, { passive: true });
      node.addEventListener("touchstart", onIntent, { passive: true });
      return () => {
        node.removeEventListener("wheel", onIntent);
        node.removeEventListener("pointerdown", onIntent);
        node.removeEventListener("touchstart", onIntent);
        if (cardBodyEls.get(versionId) === node) {
          cardBodyEls.delete(versionId);
        }
      };
    };
  }

  function attachCardEl(versionId: number) {
    return (node: HTMLElement) => {
      cardEls.set(versionId, node);
      return () => {
        if (cardEls.get(versionId) === node) {
          cardEls.delete(versionId);
        }
      };
    };
  }

  function releaseSyncSourceSoon(): void {
    if (syncTimer !== null) clearTimeout(syncTimer);
    syncTimer = setTimeout(() => {
      syncSourceId = null;
      syncTimer = null;
    }, 60);
  }

  function handleCardUserScrollIntent(versionId: number): void {
    if (syncSourceId !== null && syncSourceId !== versionId) {
      if (syncTimer !== null) {
        clearTimeout(syncTimer);
        syncTimer = null;
      }
      syncSourceId = null;
    }
  }

  function handleCardScroll(versionId: number, event: Event): void {
    if (!scrollSync) return;
    if (syncSourceId !== null && syncSourceId !== versionId) return;

    const sourceEl = event.currentTarget as HTMLDivElement;
    syncSourceId = versionId;
    const targetTop = sourceEl.scrollTop;

    for (const [otherId, otherEl] of cardBodyEls.entries()) {
      if (otherId === versionId) continue;
      if (minimizedIds.includes(otherId)) continue;
      if (maximizedId !== null && maximizedId !== otherId) continue;
      const maxTop = Math.max(0, otherEl.scrollHeight - otherEl.clientHeight);
      const clampedTop = Math.min(targetTop, maxTop);
      if (Math.abs(otherEl.scrollTop - clampedTop) > 1) {
        otherEl.scrollTop = clampedTop;
      }
    }

    releaseSyncSourceSoon();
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

    const bodyEl = cardBodyEls.get(card.version.id);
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
    const el = cardEls.get(nextId);
    if (el) {
      el.scrollIntoView({
        inline: "nearest",
        block: "nearest",
        behavior: prefersReducedMotion() ? "auto" : "smooth",
      });
    }
  }

  function startResize(
    cardId: number,
    axis: "width" | "height",
    event: PointerEvent,
  ): void {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    resizeState = {
      cardId,
      axis,
      startPos: axis === "width" ? event.clientX : event.clientY,
      startSize: axis === "width" ? getCardWidth(cardId) : getCardHeight(cardId),
    };
  }

  function moveResize(event: PointerEvent): void {
    if (!resizeState) return;
    const currentPos =
      resizeState.axis === "width" ? event.clientX : event.clientY;
    const rawSize = resizeState.startSize + (currentPos - resizeState.startPos);
    if (resizeState.axis === "width") {
      const clamped = Math.min(
        MAX_DRAG_CARD_WIDTH,
        Math.max(MIN_CARD_WIDTH, Math.round(rawSize)),
      );
      customWidths = { ...customWidths, [resizeState.cardId]: clamped };
    } else {
      const clamped = Math.min(
        MAX_CARD_HEIGHT,
        Math.max(MIN_CARD_HEIGHT, Math.round(rawSize)),
      );
      customHeights = { ...customHeights, [resizeState.cardId]: clamped };
    }
  }

  function endResize(event: PointerEvent): void {
    if (!resizeState) return;
    const handle = event.currentTarget as HTMLElement;
    if (handle.hasPointerCapture(event.pointerId)) {
      handle.releasePointerCapture(event.pointerId);
    }
    resizeState = null;
  }

  function handleResizeKeydown(
    cardId: number,
    axis: "width" | "height",
    event: KeyboardEvent,
  ): void {
    const step = event.shiftKey ? 40 : 16;
    if (axis === "width" && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
      event.preventDefault();
      event.stopPropagation();
      const dir = event.key === "ArrowRight" ? 1 : -1;
      const next = Math.min(
        MAX_DRAG_CARD_WIDTH,
        Math.max(MIN_CARD_WIDTH, getCardWidth(cardId) + dir * step),
      );
      customWidths = { ...customWidths, [cardId]: next };
    } else if (axis === "height" && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      event.stopPropagation();
      const dir = event.key === "ArrowDown" ? 1 : -1;
      const next = Math.min(
        MAX_CARD_HEIGHT,
        Math.max(MIN_CARD_HEIGHT, getCardHeight(cardId) + dir * step),
      );
      customHeights = { ...customHeights, [cardId]: next };
    }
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
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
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

  async function openRestoreModal(version: VersionMeta, event: MouseEvent): Promise<void> {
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
    if (isEditableTarget(event.target) || isResizeSliderTarget(event.target)) return;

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
      if (syncTimer !== null) {
        clearTimeout(syncTimer);
        syncTimer = null;
      }
    };
  });
</script>

<div class="compare-root" role="region" aria-label="Compare versions">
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
        <span class="rail-hint">Select {MIN_SELECT}–{MAX_SELECT}</span>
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
                handleCheckboxChange(item.ver.id, (e.currentTarget as HTMLInputElement).checked);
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

  <!-- Right main compare workspace -->
  <div class="compare-main">
    <div class="compare-toolbar" role="toolbar" aria-label="Compare controls">
      <div class="toolbar-group">
        <label class="range-control">
          <span class="control-label">Width</span>
          <input
            type="range"
            min={MIN_CARD_WIDTH}
            max={MAX_CARD_WIDTH}
            step="10"
            value={sharedWidth}
            oninput={handleSharedWidthInput}
            aria-label="Shared card width"
          />
          <span class="control-value">{sharedWidth}px</span>
        </label>

        <label class="range-control">
          <span class="control-label">Height</span>
          <input
            type="range"
            min={MIN_CARD_HEIGHT}
            max={MAX_CARD_HEIGHT}
            step="10"
            value={sharedHeight}
            oninput={handleSharedHeightInput}
            aria-label="Shared card height"
          />
          <span class="control-value">{sharedHeight}px</span>
        </label>
      </div>

      <div class="toolbar-group">
        <button
          type="button"
          class="btn btn-compact"
          onclick={equaliseWidths}
          aria-label="Equalise card widths"
          data-tooltip
        >
          <Equal size={14} strokeWidth={1.75} aria-hidden="true" />
          <span>Equalise</span>
        </button>

        <button
          type="button"
          class="btn btn-compact"
          onclick={resetLayout}
          aria-label="Reset layout"
          data-tooltip
        >
          <RotateCcw size={14} strokeWidth={1.75} aria-hidden="true" />
          <span>Reset</span>
        </button>

        <button
          type="button"
          class={["btn btn-compact", scrollSync && "btn-active"]}
          aria-pressed={scrollSync}
          onclick={() => (scrollSync = !scrollSync)}
          aria-label="Toggle vertical scroll sync"
          data-tooltip
        >
          <ArrowUpDown size={14} strokeWidth={1.75} aria-hidden="true" />
          <span>Scroll sync</span>
        </button>
      </div>

      <div class="toolbar-group toolbar-group-end">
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

        <button
          type="button"
          class="icon-btn"
          aria-label="Close compare (Esc)"
          data-tooltip
          onclick={onClose}
        >
          <X size={16} strokeWidth={1.75} aria-hidden="true" />
        </button>
      </div>
    </div>

    <div class="cards-stage">
      {#if loading && orderedCards.length === 0}
        <div class="stage-empty">
          <p class="stage-empty-text">Loading version comparison…</p>
        </div>
      {:else if orderedCards.length === 0}
        <div class="stage-empty">
          <p class="stage-empty-text">
            {#if versions.length === 0}
              No history saved for this file yet.
            {:else if versions.length === 1}
              No earlier version yet. Changes made next will appear here.
            {:else if selectedIds.length === 1}
              Select 1 more version from the left rail to compare.
            {:else}
              Select {MIN_SELECT} to {MAX_SELECT} versions from the left rail to compare.
            {/if}
          </p>
        </div>
      {:else}
        <div class={["cards-row", maximizedId !== null && "cards-row-max"]}>
          {#each cardViewItems as view (view.card.version.id)}
            {#if view.isMinimized && !view.isHiddenByMax}
              <button
                type="button"
                class="card-minimized"
                style:--card-accent={`var(--slot-${view.card.colorSlot})`}
                aria-label={`Expand v${view.card.version.versionNumber}`}
                data-tooltip
                onclick={() => toggleMinimise(view.card.version.id)}
              >
                <span
                  class="version-dot"
                  style:background={`var(--slot-${view.card.colorSlot})`}
                  aria-hidden="true"
                ></span>
                <span class="minimized-label">v{view.card.version.versionNumber}</span>
              </button>
            {:else}
              <article
                class={[
                  "version-card",
                  view.isActive && "card-active",
                  view.isMaximized && "card-maximized",
                  view.isHiddenByMax && "card-hidden",
                ]}
                data-active={view.isActive ? "true" : "false"}
                style:--card-accent={`var(--slot-${view.card.colorSlot})`}
                style:width={view.isMaximized ? undefined : `${view.cardWidth}px`}
                style:height={view.isMaximized ? undefined : `${view.cardHeight}px`}
                {@attach attachCardEl(view.card.version.id)}
                onpointerdown={() => (activeCardId = view.card.version.id)}
              >
                <header class="card-header">
                  <div class="card-header-top">
                    <div class="card-title-group">
                      <span
                        class="version-dot"
                        style:background={`var(--slot-${view.card.colorSlot})`}
                        aria-hidden="true"
                      ></span>
                      <span class="card-version">v{view.card.version.versionNumber}</span>
                      <span class="card-time truncate">
                        {formatExactTimestamp(view.card.version.createdAt)}
                      </span>
                    </div>
                    <div class="card-window-actions">
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={view.isMaximized
                          ? `Restore v${view.card.version.versionNumber} size`
                          : `Maximise v${view.card.version.versionNumber}`}
                        data-tooltip
                        onclick={() => toggleMaximise(view.card.version.id)}
                      >
                        {#if view.isMaximized}
                          <Minimize2 size={14} strokeWidth={1.75} aria-hidden="true" />
                        {:else}
                          <Maximize2 size={14} strokeWidth={1.75} aria-hidden="true" />
                        {/if}
                      </button>
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={`Minimise v${view.card.version.versionNumber}`}
                        data-tooltip
                        onclick={() => toggleMinimise(view.card.version.id)}
                      >
                        <Minus size={14} strokeWidth={1.75} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        class="icon-btn"
                        aria-label={`Close v${view.card.version.versionNumber}`}
                        data-tooltip
                        onclick={() => closeCard(view.card.version.id)}
                      >
                        <X size={14} strokeWidth={1.75} aria-hidden="true" />
                      </button>
                    </div>
                  </div>

                  <div class="card-header-sub">
                    <div class="card-stats">
                      <span class="source-badge">{view.card.version.source}</span>
                      {#if view.card.baseVersionId !== null}
                        <span class="version-delta">
                          <span class="delta-add">+{view.card.addedLines}</span>
                          <span class="delta-del">-{view.card.removedLines}</span>
                        </span>
                      {:else}
                        <span class="card-base-label">Baseline</span>
                      {/if}
                    </div>
                    <button
                      type="button"
                      class="btn btn-compact"
                      disabled={loading || (view.card.version.isCurrent && !fileMissing)}
                      aria-label={view.card.version.isCurrent && !fileMissing
                        ? `v${view.card.version.versionNumber} is already on disk`
                        : `Restore this version (v${view.card.version.versionNumber})`}
                      data-tooltip
                      onclick={(e) => void openRestoreModal(view.card.version, e)}
                    >
                      <RotateCcw size={13} strokeWidth={1.75} aria-hidden="true" />
                      <span>{view.card.version.isCurrent && !fileMissing ? "Current" : "Restore"}</span>
                    </button>
                  </div>
                </header>

                <div
                  class="card-body"
                  {@attach attachCardBody(view.card.version.id)}
                  onscroll={(e) => handleCardScroll(view.card.version.id, e)}
                >
                  {#each view.card.rows as row, rowIdx (`${view.card.version.id}-${view.card.loadedOffset + rowIdx}`)}
                    <div
                      class={rowClass(row, view.isActive, view.cardActiveHunk)}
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
                </div>

                {#if !view.isMaximized}
                  <div
                    class="resize-handle-right"
                    role="slider"
                    aria-orientation="vertical"
                    aria-label={`Resize v${view.card.version.versionNumber} width`}
                    aria-valuenow={view.cardWidth}
                    aria-valuemin={MIN_CARD_WIDTH}
                    aria-valuemax={MAX_DRAG_CARD_WIDTH}
                    tabindex="0"
                    onpointerdown={(e) => startResize(view.card.version.id, "width", e)}
                    onpointermove={moveResize}
                    onpointerup={endResize}
                    onpointercancel={endResize}
                    onkeydown={(e) => handleResizeKeydown(view.card.version.id, "width", e)}
                  ></div>
                  <div
                    class="resize-handle-bottom"
                    role="slider"
                    aria-orientation="horizontal"
                    aria-label={`Resize v${view.card.version.versionNumber} height`}
                    aria-valuenow={view.cardHeight}
                    aria-valuemin={MIN_CARD_HEIGHT}
                    aria-valuemax={MAX_CARD_HEIGHT}
                    tabindex="0"
                    onpointerdown={(e) => startResize(view.card.version.id, "height", e)}
                    onpointermove={moveResize}
                    onpointerup={endResize}
                    onpointercancel={endResize}
                    onkeydown={(e) => handleResizeKeydown(view.card.version.id, "height", e)}
                  ></div>
                {/if}
              </article>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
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

    position: fixed;
    inset: 52px 0 0 0;
    z-index: 35;
    display: flex;
    background: var(--reader);
    color: var(--text);
    font-family: var(--ui-font);
    font-size: 13px;
    border-top: 1px solid var(--line);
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

  /* Main compare workspace */
  .compare-main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--reader);
  }

  .compare-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px;
    padding: 8px 16px;
    background: var(--list);
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }

  .toolbar-group {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toolbar-group-end {
    margin-left: auto;
  }

  .range-control {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
  }

  .range-control input[type="range"] {
    width: 88px;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .control-label {
    white-space: nowrap;
  }

  .control-value {
    width: 40px;
    font-family: var(--mono-font);
    font-size: 11px;
    color: var(--text);
    text-align: right;
    flex-shrink: 0;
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

  .icon-btn:hover:not(:disabled) {
    background: var(--selected);
    color: var(--text);
  }

  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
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

  /* Cards stage */
  .cards-stage {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow-x: auto;
    overflow-y: auto;
    padding: 16px;
    background: var(--reader);
  }

  .stage-empty {
    height: 100%;
    min-height: 240px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .stage-empty-text {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }

  .cards-row {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    min-height: 100%;
  }

  .cards-row-max {
    height: 100%;
  }

  .card-minimized {
    appearance: none;
    width: 40px;
    min-height: 160px;
    flex-shrink: 0;
    padding: 12px 4px;
    border-radius: 8px;
    border: 1px solid var(--line);
    border-top: 3px solid var(--card-accent);
    background: var(--reader);
    color: var(--text);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    cursor: pointer;
    font-family: var(--mono-font);
    font-size: 12px;
    font-weight: 600;
  }

  .card-minimized:hover {
    background: var(--list);
  }

  .minimized-label {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
  }

  .version-card {
    position: relative;
    min-width: 280px;
    min-height: 260px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-radius: 8px;
    border: 1px solid var(--line);
    border-top: 3px solid var(--card-accent);
    background: var(--reader);
    overflow: hidden;
  }

  .version-card.card-active {
    border-color: var(--card-accent);
  }

  .version-card.card-maximized {
    flex: 1;
    width: auto;
    height: 100%;
    min-height: 260px;
  }

  .version-card.card-hidden {
    display: none;
  }

  .card-header {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px;
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--card-accent) 6%, var(--list));
    flex-shrink: 0;
  }

  .card-active .card-header {
    background: color-mix(in srgb, var(--card-accent) 11%, var(--list));
  }

  .card-header-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .card-title-group {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .card-version {
    font-family: var(--mono-font);
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
    flex-shrink: 0;
  }

  .card-time {
    font-size: 11px;
    color: var(--muted);
    min-width: 0;
  }

  .card-window-actions {
    display: flex;
    align-items: center;
    gap: 0;
    flex-shrink: 0;
  }

  .card-header-sub {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .card-stats {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .card-base-label {
    font-size: 11px;
    color: var(--muted);
  }

  /* Diff lines (plain text only) */
  .card-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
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

  /* Resize handles */
  .resize-handle-right {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 8px;
    width: 8px;
    cursor: col-resize;
    background: transparent;
    touch-action: none;
  }

  .resize-handle-right:hover {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }

  .resize-handle-right:focus-visible {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .resize-handle-bottom {
    position: absolute;
    left: 0;
    right: 8px;
    bottom: 0;
    height: 8px;
    cursor: row-resize;
    background: transparent;
    touch-action: none;
  }

  .resize-handle-bottom:hover {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }

  .resize-handle-bottom:focus-visible {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    outline: 2px solid var(--accent);
    outline-offset: -2px;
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
