import type {
  CompareCardData,
  CompareLineCell,
  ComparePayload,
  DiffLineKind,
  InlineSpan,
  VersionMeta,
} from "$lib/types";

const DEFAULT_FILE_PATH = "notes/sync-architecture.md";
const DEFAULT_CHUNK_LIMIT = 250;
const MAX_COMPARE_CARDS = 5;

const BASE_NOW_SEC = Math.floor(Date.now() / 1000);

interface MockRevision {
  meta: VersionMeta;
  lines: string[];
}

const V1_LINES = [
  "# Local Sync Architecture",
  "",
  "## Goals",
  "- Keep watched folders read-only during background scans.",
  "- Surface new and modified Markdown files within one second.",
  "- Persist snapshots in SQLite with WAL mode enabled.",
  "",
  "## Scanning",
  "The scanner walks each registered folder off the main thread.",
  "Hidden directories and build artifacts are skipped automatically.",
  "Files are hashed only when byte length or modified time changes.",
  "",
  "## Storage",
  "Each snapshot stores raw UTF-8 bytes and its SHA-256 digest.",
  "Old versions remain addressable by integer ID.",
  "",
  "## Next Steps",
  "- Add debounce handling for rapid agent saves.",
  "- Define safe restore semantics.",
];

const V2_LINES = [
  "# Local Sync Architecture",
  "",
  "## Goals",
  "- Keep watched folders read-only unless the user explicitly saves or restores.",
  "- Surface new and modified Markdown files within 300 ms.",
  "- Persist snapshots in SQLite with WAL mode enabled.",
  "",
  "## Scanning",
  "The scanner walks each registered folder off the main thread.",
  "Hidden directories and build artifacts are skipped automatically.",
  "Files are re-hashed only when byte length or modified time changes.",
  "",
  "## Debouncing",
  "Watcher events are coalesced per path with a 300 ms window.",
  "Temporary atomic write files matching `.md-edit-tmp-*` are ignored.",
  "",
  "## Storage",
  "Each snapshot stores raw UTF-8 bytes and its SHA-256 digest.",
  "Old versions remain addressable by integer ID.",
  "",
  "## Next Steps",
  "- Add symlink containment checks before restoring.",
  "- Define conflict reporting when disk bytes diverge.",
];

const V3_LINES = [
  "# Local Sync Architecture",
  "",
  "## Goals",
  "- Keep watched folders read-only unless the user explicitly saves or restores.",
  "- Surface new and modified Markdown files within 300 ms.",
  "- Persist snapshots in SQLite with WAL mode and busy timeout enabled.",
  "- Show clear recovery notices if the history store becomes unavailable.",
  "",
  "## Scanning",
  "The scanner walks each registered folder off the main thread.",
  "Hidden directories, symlinks outside root, and build artifacts are skipped.",
  "Files are re-hashed only when byte length or modified time changes.",
  "",
  "## Debouncing",
  "Watcher events are coalesced per path with a 300 ms window.",
  "Temporary atomic write files matching `.md-edit-tmp-*` are ignored.",
  "Changes made while the app is closed appear as one version at next launch.",
  "",
  "## Storage",
  "Each snapshot stores raw UTF-8 bytes and its SHA-256 digest.",
  "Old versions remain addressable by stable integer ID.",
  "",
  "## Restore Safety",
  "Restoring checks the loaded disk hash before writing.",
  "Line endings, trailing newlines, and file permissions are preserved.",
  "",
  "## Next Steps",
  "- Define conflict reporting when disk bytes diverge.",
];

const V4_LINES = [
  "# Local Sync Architecture",
  "",
  "## Goals",
  "- Keep watched folders read-only unless the user explicitly saves or restores.",
  "- Surface new and modified Markdown files within 300 ms.",
  "- Persist snapshots in SQLite with WAL mode and busy timeout enabled.",
  "- Show clear recovery notices if the history store becomes unavailable.",
  "",
  "## Scanning",
  "The scanner walks each registered folder off the main thread.",
  "Hidden directories, symlinks outside root, and build artifacts are skipped.",
  "Files are re-hashed only when byte length or modified time changes.",
  "",
  "## Debouncing",
  "Watcher events are coalesced per path with a 300 ms window.",
  "Temporary atomic write files matching `.md-edit-tmp-*` are ignored.",
  "Changes made while the app is closed appear as one version at next launch.",
  "",
  "## Storage",
  "Each snapshot stores raw UTF-8 bytes, line endings, and SHA-256 digest.",
  "Old versions remain addressable by stable integer ID.",
  "Per-file history can be wiped from the rail if a secret was committed.",
  "",
  "## Restore Safety",
  "Restoring verifies symlink containment and disk hash before writing.",
  "Current disk bytes are backed up to history prior to overwrite.",
  "Line endings, trailing newlines, and file permissions are preserved.",
  "",
  "## Recreating Deleted Files",
  "If a watched file is deleted on disk, history is retained.",
  "Restoring asks for explicit confirmation before recreating the path.",
];

const V5_LINES = [
  "# Local Sync Architecture",
  "",
  "## Goals",
  "- Keep watched folders read-only unless the user explicitly saves or restores.",
  "- Surface new and modified Markdown files within 300 ms.",
  "- Persist snapshots in SQLite with WAL mode and busy timeout enabled.",
  "- Keep files readable even when the history store is unhealthy.",
  "",
  "## Scanning",
  "The scanner walks each registered folder off the main thread.",
  "Hidden directories, symlinks outside root, and build artifacts are skipped.",
  "Files are re-hashed only when byte length or modified time changes.",
  "Renamed files are tracked as new files.",
  "",
  "## Debouncing",
  "Watcher events are coalesced per path with a 300 ms window.",
  "Temporary atomic write files matching `.md-edit-tmp-*` are ignored.",
  "Changes made while the app is closed appear as one version at next launch.",
  "",
  "## Storage",
  "Each snapshot stores raw UTF-8 bytes, line endings, and SHA-256 digest.",
  "Old versions remain addressable by stable integer ID.",
  "Per-file history can be wiped from the rail if a secret was accidentally written.",
  "",
  "## Restore Safety",
  "Restoring verifies symlink containment and disk hash before writing (no force bypass).",
  "Current disk bytes are backed up to history prior to overwrite when history is enabled.",
  "Line endings, trailing newlines, and file permissions are preserved.",
  "",
  "## Recreating Deleted Files",
  "If a watched file is deleted on disk, history is retained.",
  "Restoring asks for explicit confirmation before recreating the path.",
  "",
  "## Multi-Version Compare",
  "Open up to five versions side by side, oldest on the left.",
  "Large diffs load in chunks so scrolling stays responsive.",
];

function byteLength(lines: string[]): number {
  return lines.join("\n").length + 1;
}

function makeFakeHash(seed: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < seed.length; i += 1) {
    const ch = seed.charCodeAt(i);
    h1 ^= ch;
    h1 = Math.imul(h1, 0x01000193);
    h2 ^= ch + i;
    h2 = Math.imul(h2, 0x85ebca6b);
  }
  const partA = (h1 >>> 0).toString(16).padStart(8, "0");
  const partB = (h2 >>> 0).toString(16).padStart(8, "0");
  return `${partA}${partB}${partA}${partB}`.slice(0, 32);
}

interface RawDiffOp {
  kind: DiffLineKind;
  oldIdx: number | null;
  newIdx: number | null;
  text: string;
}

function computeLineOps(oldLines: string[], newLines: string[]): RawDiffOp[] {
  const n = oldLines.length;
  const m = newLines.length;

  // Trim shared prefix and suffix to keep LCS compact and fast on large mocks.
  let prefix = 0;
  while (prefix < n && prefix < m && oldLines[prefix] === newLines[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < n - prefix &&
    suffix < m - prefix &&
    oldLines[n - 1 - suffix] === newLines[m - 1 - suffix]
  ) {
    suffix += 1;
  }

  const ops: RawDiffOp[] = [];
  for (let i = 0; i < prefix; i += 1) {
    ops.push({ kind: "equal", oldIdx: i, newIdx: i, text: newLines[i] });
  }

  const midOld = n - prefix - suffix;
  const midNew = m - prefix - suffix;

  if (midOld === 0) {
    for (let j = 0; j < midNew; j += 1) {
      ops.push({
        kind: "insert",
        oldIdx: null,
        newIdx: prefix + j,
        text: newLines[prefix + j],
      });
    }
  } else if (midNew === 0) {
    for (let i = 0; i < midOld; i += 1) {
      ops.push({
        kind: "delete",
        oldIdx: prefix + i,
        newIdx: null,
        text: oldLines[prefix + i],
      });
    }
  } else if (midOld * midNew <= 25_000) {
    const dp: Uint16Array[] = Array.from(
      { length: midOld + 1 },
      () => new Uint16Array(midNew + 1),
    );
    for (let i = midOld - 1; i >= 0; i -= 1) {
      for (let j = midNew - 1; j >= 0; j -= 1) {
        if (oldLines[prefix + i] === newLines[prefix + j]) {
          dp[i][j] = dp[i + 1][j + 1] + 1;
        } else {
          dp[i][j] = dp[i + 1][j] >= dp[i][j + 1] ? dp[i + 1][j] : dp[i][j + 1];
        }
      }
    }
    let i = 0;
    let j = 0;
    while (i < midOld && j < midNew) {
      if (oldLines[prefix + i] === newLines[prefix + j]) {
        ops.push({
          kind: "equal",
          oldIdx: prefix + i,
          newIdx: prefix + j,
          text: newLines[prefix + j],
        });
        i += 1;
        j += 1;
      } else if (dp[i + 1][j] >= dp[i][j + 1]) {
        ops.push({
          kind: "delete",
          oldIdx: prefix + i,
          newIdx: null,
          text: oldLines[prefix + i],
        });
        i += 1;
      } else {
        ops.push({
          kind: "insert",
          oldIdx: null,
          newIdx: prefix + j,
          text: newLines[prefix + j],
        });
        j += 1;
      }
    }
    while (i < midOld) {
      ops.push({
        kind: "delete",
        oldIdx: prefix + i,
        newIdx: null,
        text: oldLines[prefix + i],
      });
      i += 1;
    }
    while (j < midNew) {
      ops.push({
        kind: "insert",
        oldIdx: null,
        newIdx: prefix + j,
        text: newLines[prefix + j],
      });
      j += 1;
    }
  } else {
    // Line-aligned fallback for very large synthetic diffs.
    const maxMid = Math.max(midOld, midNew);
    for (let k = 0; k < maxMid; k += 1) {
      const oi = k < midOld ? prefix + k : null;
      const ni = k < midNew ? prefix + k : null;
      if (oi !== null && ni !== null && oldLines[oi] === newLines[ni]) {
        ops.push({ kind: "equal", oldIdx: oi, newIdx: ni, text: newLines[ni] });
      } else {
        if (oi !== null) {
          ops.push({ kind: "delete", oldIdx: oi, newIdx: null, text: oldLines[oi] });
        }
        if (ni !== null) {
          ops.push({ kind: "insert", oldIdx: null, newIdx: ni, text: newLines[ni] });
        }
      }
    }
  }

  for (let s = 0; s < suffix; s += 1) {
    const oi = n - suffix + s;
    const ni = m - suffix + s;
    ops.push({ kind: "equal", oldIdx: oi, newIdx: ni, text: newLines[ni] });
  }

  return ops;
}

function tokenizeWords(line: string): string[] {
  return line.match(/[A-Za-z0-9_.-]+|\s+|[^A-Za-z0-9_.\s-]+/g) ?? [];
}

function computeWordSpans(oldText: string, newText: string): {
  oldSpans: InlineSpan[];
  newSpans: InlineSpan[];
} {
  const a = tokenizeWords(oldText);
  const b = tokenizeWords(newText);
  const n = a.length;
  const m = b.length;

  let prefix = 0;
  while (prefix < n && prefix < m && a[prefix] === b[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  while (
    suffix < n - prefix &&
    suffix < m - prefix &&
    a[n - 1 - suffix] === b[m - 1 - suffix]
  ) {
    suffix += 1;
  }

  const build = (tokens: string[], total: number): InlineSpan[] => {
    const spans: InlineSpan[] = [];
    const push = (text: string, changed: boolean) => {
      if (!text) return;
      const last = spans[spans.length - 1];
      if (last && last.changed === changed) {
        last.text += text;
      } else {
        spans.push({ text, changed });
      }
    };
    push(tokens.slice(0, prefix).join(""), false);
    push(tokens.slice(prefix, total - suffix).join(""), true);
    push(tokens.slice(total - suffix).join(""), false);
    return spans;
  };

  return {
    oldSpans: build(a, n),
    newSpans: build(b, m),
  };
}

function buildOrigins(revisions: MockRevision[]): Map<number, number[]> {
  const origins = new Map<number, number[]>();
  let prevLines: string[] = [];
  let prevOrigins: number[] = [];

  for (const rev of revisions) {
    if (prevLines.length === 0) {
      const firstOrigins = rev.lines.map(() => rev.meta.id);
      origins.set(rev.meta.id, firstOrigins);
      prevLines = rev.lines;
      prevOrigins = firstOrigins;
      continue;
    }

    const ops = computeLineOps(prevLines, rev.lines);
    const nextOrigins: number[] = new Array(rev.lines.length).fill(rev.meta.id);
    for (const op of ops) {
      if (op.kind === "equal" && op.oldIdx !== null && op.newIdx !== null) {
        nextOrigins[op.newIdx] = prevOrigins[op.oldIdx] ?? rev.meta.id;
      } else if (op.kind === "insert" && op.newIdx !== null) {
        nextOrigins[op.newIdx] = rev.meta.id;
      }
    }
    origins.set(rev.meta.id, nextOrigins);
    prevLines = rev.lines;
    prevOrigins = nextOrigins;
  }

  return origins;
}

function countChanges(oldLines: string[], newLines: string[]): {
  addedLines: number;
  removedLines: number;
} {
  const ops = computeLineOps(oldLines, newLines);
  let addedLines = 0;
  let removedLines = 0;
  for (const op of ops) {
    if (op.kind === "insert") addedLines += 1;
    else if (op.kind === "delete") removedLines += 1;
  }
  return { addedLines, removedLines };
}

function buildCardRows(
  oldLines: string[] | null,
  oldOrigins: number[] | null,
  newLines: string[],
  newOrigins: number[],
): {
  rows: CompareLineCell[];
  addedLines: number;
  removedLines: number;
  hunkCount: number;
} {
  if (!oldLines) {
    const rows: CompareLineCell[] = newLines.map((text, idx) => ({
      lineNo: idx + 1,
      kind: "equal",
      text,
      spans: [],
      introducedByVersionId: newOrigins[idx] ?? null,
      hunkIndex: null,
    }));
    return { rows, addedLines: 0, removedLines: 0, hunkCount: 0 };
  }

  const ops = computeLineOps(oldLines, newLines);
  const rows: CompareLineCell[] = [];
  let addedLines = 0;
  let removedLines = 0;
  let hunkCount = 0;
  let inHunk = false;

  let idx = 0;
  while (idx < ops.length) {
    const op = ops[idx];
    if (op.kind === "equal") {
      inHunk = false;
      rows.push({
        lineNo: (op.newIdx ?? 0) + 1,
        kind: "equal",
        text: op.text,
        spans: [],
        introducedByVersionId:
          op.newIdx !== null ? (newOrigins[op.newIdx] ?? null) : null,
        hunkIndex: null,
      });
      idx += 1;
      continue;
    }

    if (!inHunk) {
      inHunk = true;
      hunkCount += 1;
    }
    const currentHunk = hunkCount - 1;

    // Collect contiguous delete + insert run so paired lines receive inline word spans.
    const deletes: RawDiffOp[] = [];
    const inserts: RawDiffOp[] = [];
    while (idx < ops.length && ops[idx].kind !== "equal") {
      if (ops[idx].kind === "delete") deletes.push(ops[idx]);
      else inserts.push(ops[idx]);
      idx += 1;
    }

    const pairCount = Math.min(deletes.length, inserts.length);
    for (let p = 0; p < deletes.length; p += 1) {
      const delOp = deletes[p];
      removedLines += 1;
      const spans =
        p < pairCount
          ? computeWordSpans(delOp.text, inserts[p].text).oldSpans
          : [];
      rows.push({
        lineNo: delOp.oldIdx !== null ? delOp.oldIdx + 1 : null,
        kind: "delete",
        text: delOp.text,
        spans,
        introducedByVersionId:
          delOp.oldIdx !== null && oldOrigins
            ? (oldOrigins[delOp.oldIdx] ?? null)
            : null,
        hunkIndex: currentHunk,
      });
    }
    for (let p = 0; p < inserts.length; p += 1) {
      const insOp = inserts[p];
      addedLines += 1;
      const spans =
        p < pairCount
          ? computeWordSpans(deletes[p].text, insOp.text).newSpans
          : [];
      rows.push({
        lineNo: insOp.newIdx !== null ? insOp.newIdx + 1 : null,
        kind: "insert",
        text: insOp.text,
        spans,
        introducedByVersionId:
          insOp.newIdx !== null ? (newOrigins[insOp.newIdx] ?? null) : null,
        hunkIndex: currentHunk,
      });
    }
  }

  return { rows, addedLines, removedLines, hunkCount };
}

const RAW_REVISIONS: {
  id: number;
  versionNumber: number;
  source: "app" | "outside";
  secondsAgo: number;
  pinnedReviewed: boolean;
  isCurrent: boolean;
  lines: string[];
}[] = [
  {
    id: 101,
    versionNumber: 1,
    source: "outside",
    secondsAgo: 60 * 60 * 48,
    pinnedReviewed: true,
    isCurrent: false,
    lines: V1_LINES,
  },
  {
    id: 102,
    versionNumber: 2,
    source: "outside",
    secondsAgo: 60 * 60 * 19,
    pinnedReviewed: false,
    isCurrent: false,
    lines: V2_LINES,
  },
  {
    id: 103,
    versionNumber: 3,
    source: "app",
    secondsAgo: 60 * 60 * 3,
    pinnedReviewed: true,
    isCurrent: false,
    lines: V3_LINES,
  },
  {
    id: 104,
    versionNumber: 4,
    source: "outside",
    secondsAgo: 60 * 42,
    pinnedReviewed: false,
    isCurrent: false,
    lines: V4_LINES,
  },
  {
    id: 105,
    versionNumber: 5,
    source: "app",
    secondsAgo: 60 * 6,
    pinnedReviewed: false,
    isCurrent: true,
    lines: V5_LINES,
  },
];

const MOCK_REVISIONS: MockRevision[] = RAW_REVISIONS.map((entry, idx) => {
  const prev = idx > 0 ? RAW_REVISIONS[idx - 1].lines : [];
  const delta = idx > 0 ? countChanges(prev, entry.lines) : { addedLines: entry.lines.length, removedLines: 0 };
  return {
    meta: {
      id: entry.id,
      filePath: DEFAULT_FILE_PATH,
      versionNumber: entry.versionNumber,
      hash: makeFakeHash(`v${entry.versionNumber}:${entry.lines.join("\n")}`),
      byteLen: byteLength(entry.lines),
      source: entry.source,
      createdAt: BASE_NOW_SEC - entry.secondsAgo,
      pinnedReviewed: entry.pinnedReviewed,
      addedLines: delta.addedLines,
      removedLines: delta.removedLines,
      isCurrent: entry.isCurrent,
    },
    lines: entry.lines,
  };
});

export const MOCK_VERSIONS: VersionMeta[] = MOCK_REVISIONS.map((rev) => rev.meta);

function buildPayloadFromRevisions(
  revisions: MockRevision[],
  fileId: number,
  fileName: string,
  versionIds: number[],
  chunkOffset: number,
  chunkLimit: number,
): ComparePayload {
  const safeOffset = Math.max(0, Math.floor(chunkOffset));
  const safeLimit = Math.max(1, Math.floor(chunkLimit));

  const revisionById = new Map(revisions.map((r) => [r.meta.id, r]));
  const uniqueIds = Array.from(new Set(versionIds)).filter((id) =>
    revisionById.has(id),
  );
  const selected = uniqueIds
    .map((id) => revisionById.get(id)!)
    .sort(
      (a, b) =>
        a.meta.versionNumber - b.meta.versionNumber ||
        a.meta.createdAt - b.meta.createdAt ||
        a.meta.id - b.meta.id,
    )
    .slice(0, MAX_COMPARE_CARDS);

  const originsById = buildOrigins(revisions);
  const latest = revisions[revisions.length - 1];

  const cards: CompareCardData[] = selected.map((rev, idx) => {
    const prev = idx > 0 ? selected[idx - 1] : null;
    const revOrigins = originsById.get(rev.meta.id) ?? rev.lines.map(() => rev.meta.id);
    const prevOrigins = prev
      ? (originsById.get(prev.meta.id) ?? prev.lines.map(() => prev.meta.id))
      : null;

    const built = buildCardRows(
      prev ? prev.lines : null,
      prevOrigins,
      rev.lines,
      revOrigins,
    );

    const slicedRows = built.rows.slice(safeOffset, safeOffset + safeLimit);
    return {
      version: rev.meta,
      colorSlot: (idx % MAX_COMPARE_CARDS) as 0 | 1 | 2 | 3 | 4,
      baseVersionId: prev ? prev.meta.id : null,
      addedLines: built.addedLines,
      removedLines: built.removedLines,
      hunkCount: built.hunkCount,
      totalRows: built.rows.length,
      loadedOffset: safeOffset,
      rows: slicedRows,
      hasMore: safeOffset + slicedRows.length < built.rows.length,
    };
  });

  return {
    fileId,
    fileName,
    fileMissing: false,
    diskHash: latest ? latest.meta.hash : null,
    cards,
  };
}

export function buildMockComparePayload(
  fileId: number,
  fileName: string,
  versionIds: number[],
  chunkOffset = 0,
  chunkLimit = DEFAULT_CHUNK_LIMIT,
): ComparePayload {
  return buildPayloadFromRevisions(
    MOCK_REVISIONS,
    fileId,
    fileName,
    versionIds,
    chunkOffset,
    chunkLimit,
  );
}

function generateLargeLines(variant: 1 | 2 | 3, totalLines = 1200): string[] {
  const lines: string[] = [];
  for (let i = 1; i <= totalLines; i += 1) {
    if (i === 1) {
      lines.push("# Large Migration Audit Report");
    } else if (i % 40 === 0) {
      lines.push(`## Section ${i / 40}`);
    } else if (variant >= 2 && i % 40 === 12) {
      lines.push(`- Check ${i}: verified checksum and latency budget (updated in v2).`);
    } else if (variant >= 3 && i % 40 === 24) {
      lines.push(`- Follow-up ${i}: confirmed rollback path preserves permissions (v3).`);
    } else if (i % 40 === 12) {
      lines.push(`- Check ${i}: pending checksum and latency review.`);
    } else if (i % 40 === 24) {
      lines.push(`- Follow-up ${i}: rollback verification still queued.`);
    } else {
      lines.push(`Line ${String(i).padStart(4, "0")}: indexed record confirmed read-only.`);
    }
  }
  return lines;
}

export function createLargeMockPayload(
  fileId = 99,
  fileName = "migration-report.md",
  chunkOffset = 0,
  chunkLimit = DEFAULT_CHUNK_LIMIT,
): ComparePayload {
  const v1Lines = generateLargeLines(1, 1200);
  const v2Lines = generateLargeLines(2, 1200);
  const v3Lines = generateLargeLines(3, 1200);
  const path = `reports/${fileName}`;

  const d2 = countChanges(v1Lines, v2Lines);
  const d3 = countChanges(v2Lines, v3Lines);

  const revisions: MockRevision[] = [
    {
      meta: {
        id: 201,
        filePath: path,
        versionNumber: 1,
        hash: makeFakeHash(`large-v1:${v1Lines.length}`),
        byteLen: byteLength(v1Lines),
        source: "outside",
        createdAt: BASE_NOW_SEC - 60 * 60 * 6,
        pinnedReviewed: true,
        addedLines: v1Lines.length,
        removedLines: 0,
        isCurrent: false,
      },
      lines: v1Lines,
    },
    {
      meta: {
        id: 202,
        filePath: path,
        versionNumber: 2,
        hash: makeFakeHash(`large-v2:${v2Lines.length}`),
        byteLen: byteLength(v2Lines),
        source: "outside",
        createdAt: BASE_NOW_SEC - 60 * 60 * 2,
        pinnedReviewed: false,
        addedLines: d2.addedLines,
        removedLines: d2.removedLines,
        isCurrent: false,
      },
      lines: v2Lines,
    },
    {
      meta: {
        id: 203,
        filePath: path,
        versionNumber: 3,
        hash: makeFakeHash(`large-v3:${v3Lines.length}`),
        byteLen: byteLength(v3Lines),
        source: "app",
        createdAt: BASE_NOW_SEC - 60 * 15,
        pinnedReviewed: false,
        addedLines: d3.addedLines,
        removedLines: d3.removedLines,
        isCurrent: true,
      },
      lines: v3Lines,
    },
  ];

  return buildPayloadFromRevisions(
    revisions,
    fileId,
    fileName,
    [201, 202, 203],
    chunkOffset,
    chunkLimit,
  );
}
