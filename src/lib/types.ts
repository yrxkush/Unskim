export type RenderMode = "markdown" | "plainText";

export type FileStatus = "unread" | "changed" | "read";

export interface Heading {
  level: number;
  text: string;
}

export interface LocalImageRef {
  id: number;
  relPath: string;
  alt: string;
}

export interface RenderedDocument {
  fileId: number;
  fileName: string;
  mode: RenderMode;
  html: string;
  plainText: string;
  byteLen: number;
  truncated: boolean;
  headings: Heading[];
  hasCodeBlocks: boolean;
  hasMermaid: boolean;
  localImages: LocalImageRef[];
  blockedRemoteImages: number;
}

export interface ProjectSummary {
  id: number;
  name: string;
  initialScanCompleted: boolean;
  muted: boolean;
  unreadCount: number;
  changedCount: number;
  totalCount: number;
}

export interface FileRow {
  id: number;
  projectId: number;
  projectName: string;
  relPath: string;
  fileName: string;
  size: number;
  modifiedAt: number;
  status: FileStatus;
  missing: boolean;
  diffAdded: number;
  diffRemoved: number;
}

export type DiffLineKind = "equal" | "insert" | "delete";

export interface InlineSpan {
  text: string;
  changed: boolean;
}

export interface DiffLine {
  kind: DiffLineKind;
  oldLine: number | null;
  newLine: number | null;
  text: string;
  spans: InlineSpan[];
  hunkIndex: number | null;
}

export interface SplitDiffCell {
  lineNo: number | null;
  kind: DiffLineKind;
  text: string;
  spans: InlineSpan[];
  hunkIndex: number | null;
}

export interface SplitDiffRow {
  left: SplitDiffCell | null;
  right: SplitDiffCell | null;
  hunkIndex: number | null;
}

export interface DocumentDiff {
  lines: DiffLine[];
  splitRows: SplitDiffRow[];
  addedLines: number;
  removedLines: number;
  hunkCount: number;
}

export interface IndexedOpenResult {
  indexedFileId: number;
  document: RenderedDocument;
  diff: DocumentDiff | null;
}

export interface IndexedReloadResult {
  status: "unchanged" | "missing" | "updated";
  document: RenderedDocument | null;
  diff: DocumentDiff | null;
}

export type CommentStatus = "open" | "outdated" | "resolved";

export interface CommentRow {
  id: number;
  fileId: number;
  quote: string;
  heading: string | null;
  lineStart: number | null;
  lineEnd: number | null;
  body: string;
  status: CommentStatus;
  createdAt: number;
}

export interface CopiedFeedback {
  count: number;
  text: string;
}

export interface SearchHit {
  fileId: number;
  projectId: number;
  projectName: string;
  relPath: string;
  fileName: string;
  status: FileStatus;
  snippet: string;
}

export interface LastFileMeta {
  fileId: number;
  projectName: string;
  relPath: string;
}

export interface ExternalUrlInfo {
  url: string;
  host: string | null;
  hasUserinfo: boolean;
}

export interface AppearanceCapabilities {
  blurAvailable: boolean;
  reduceTransparency: boolean;
}

export interface DemoState {
  exists: boolean;
  edited: boolean;
  projectId: number | null;
  fileId: number | null;
}

export interface AppSettings {
  sidebarWidth: number;
  fontSize: number;
  editorCommand: string;
}

export interface PendingStartup {
  fileIds: number[];
  errors: string[];
}

export interface FileEventPayload {
  fileId: number;
}

export type ReloadResult =
  | { status: "unchanged" }
  | { status: "missing" }
  | { status: "updated"; document: RenderedDocument };
