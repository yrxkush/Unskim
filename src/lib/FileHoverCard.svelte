<script lang="ts">
  export interface HoverCardData {
    fileName: string;
    relPath: string;
    projectName: string;
    status: string;
    modifiedAt: number;
    size?: number;
    diffAdded?: number;
    diffRemoved?: number;
    triageLevel?: "none" | "fyi" | "decision";
    triageReason?: string | null;
    tags?: string[];
    agent?: string | null;
    branch?: string | null;
    preview?: string | null;
    anchorRect: DOMRect;
  }

  interface Props {
    data: HoverCardData | null;
  }

  let { data }: Props = $props();

  const CARD_WIDTH = 296;
  const VIEWPORT_PAD = 10;

  let pos = $derived.by(() => {
    if (!data || typeof window === "undefined") {
      return { left: 12, top: 12 };
    }
    const r = data.anchorRect;
    // Prefer popping just to the right of the file row; fall back below if tight.
    let left = r.right + 8;
    let top = r.top;
    if (left + CARD_WIDTH + VIEWPORT_PAD > window.innerWidth) {
      left = Math.max(VIEWPORT_PAD, Math.min(r.left, window.innerWidth - CARD_WIDTH - VIEWPORT_PAD));
      top = r.bottom + 6;
    }
    const maxTop = Math.max(VIEWPORT_PAD, window.innerHeight - 190);
    if (top > maxTop) top = maxTop;
    return { left: Math.round(left), top: Math.round(Math.max(VIEWPORT_PAD, top)) };
  });

  function formatExactTime(unixSecs: number): string {
    if (!unixSecs) return "";
    return new Date(unixSecs * 1000).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  }

  function formatBytes(bytes?: number): string {
    if (typeof bytes !== "number" || bytes < 0) return "";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function formatStatus(d: HoverCardData): string {
    if (d.status === "unread") return "Unread";
    if (d.status === "changed") {
      const a = d.diffAdded ?? 0;
      const r = d.diffRemoved ?? 0;
      if (a > 0 || r > 0) return `Changed (+${a} -${r})`;
      return "Changed";
    }
    return "Read";
  }
</script>

{#if data}
  <div
    class="file-hover-card"
    role="tooltip"
    style:left={`${pos.left}px`}
    style:top={`${pos.top}px`}
  >
    <div class="hc-title">{data.fileName}</div>
    <div class="hc-path">
      {data.projectName ? `${data.projectName} / ` : ""}{data.relPath}
    </div>

    <div class="hc-meta">
      <span class={["hc-status", `st-${data.status}`]}>{formatStatus(data)}</span>
      {#if data.modifiedAt}
        <span>{formatExactTime(data.modifiedAt)}</span>
      {/if}
      {#if typeof data.size === "number"}
        <span>{formatBytes(data.size)}</span>
      {/if}
    </div>

    {#if data.triageLevel === "decision" || data.agent || data.branch}
      <div class="hc-badges">
        {#if data.triageLevel === "decision"}
          <span class="hc-badge hc-decision">
            Decision{data.triageReason ? ` · ${data.triageReason}` : ""}
          </span>
        {/if}
        {#if data.agent}
          <span class="hc-badge">{data.agent}{data.branch ? ` · ${data.branch}` : ""}</span>
        {/if}
      </div>
    {/if}

    {#if data.tags && data.tags.length > 0}
      <div class="hc-tags">
        {#each data.tags.slice(0, 6) as tg (tg)}
          <span class="hc-tag">#{tg}</span>
        {/each}
      </div>
    {/if}

    {#if data.preview}
      <p class="hc-preview">{data.preview}</p>
    {/if}
  </div>
{/if}

<style>
  .file-hover-card {
    position: fixed;
    z-index: 92;
    width: 296px;
    max-width: calc(100vw - 20px);
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--reader);
    color: var(--text);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.22);
    font-family: var(--ui-font);
    pointer-events: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .hc-title {
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .hc-path {
    font-family: var(--mono-font);
    font-size: 11px;
    line-height: 1.35;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .hc-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 11px;
    color: var(--muted);
  }

  .hc-status.st-unread,
  .hc-status.st-changed {
    color: var(--accent);
    font-weight: 600;
  }

  .hc-badges,
  .hc-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .hc-badge {
    padding: 2px 6px;
    border-radius: 4px;
    border: 1px solid var(--line);
    background: var(--list);
    font-size: 10px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .hc-badge.hc-decision {
    color: #c76b14;
    border-color: rgba(230, 126, 34, 0.45);
    background: rgba(230, 126, 34, 0.12);
    font-weight: 600;
  }

  :global(:root[data-theme="dark"]) .hc-badge.hc-decision {
    color: #f5b067;
  }

  .hc-tag {
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--line);
    font-size: 10px;
    color: var(--muted);
  }

  .hc-preview {
    margin: 0;
    padding-top: 4px;
    border-top: 1px solid var(--line);
    font-size: 11px;
    line-height: 1.4;
    color: var(--muted);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
</style>
