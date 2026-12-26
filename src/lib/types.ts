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
  cornerRadius: number;
}

export interface DemoState {
  exists: boolean;
  edited: boolean;
  projectId: number | null;
  fileId: number | null;
}

export type VersionSource = "app" | "outside";

export interface VersionMeta {
  id: number;
  filePath: string;
  versionNumber: number;
  hash: string;
  byteLen: number;
  source: VersionSource;
  createdAt: number;
  pinnedReviewed: boolean;
  addedLines: number;
  removedLines: number;
  isCurrent: boolean;
}

export interface HistoryStatus {
  enabled: boolean;
  healthy: boolean;
  errorMessage: string | null;
  totalVersions: number;
  totalBytes: number;
}

export interface FileHistoryPayload {
  versions: VersionMeta[];
  fileMissing: boolean;
  historyHealthy: boolean;
  historyEnabled: boolean;
  errorMessage: string | null;
  likelyRenamed: boolean;
}

export type LineEnding = "lf" | "crlf";

export interface EditableSource {
  content: string;
  hash: string;
  lineEnding: LineEnding;
  trailingNewline: boolean;
  byteLen: number;
  readOnly: boolean;
  readOnlyReason: string | null;
}

export type SaveFileResponse =
  | { status: "saved"; newHash: string; byteLen: number; backupStored: boolean }
  | { status: "conflict"; diskHash: string; diskContent: string | null };

export interface CompareLineCell {
  lineNo: number | null;
  kind: DiffLineKind;
  text: string;
  spans: InlineSpan[];
  introducedByVersionId: number | null;
  hunkIndex: number | null;
}

export interface CompareCardData {
  version: VersionMeta;
  colorSlot: 0 | 1 | 2 | 3 | 4;
  baseVersionId: number | null;
  addedLines: number;
  removedLines: number;
  hunkCount: number;
  totalRows: number;
  loadedOffset: number;
  rows: CompareLineCell[];
  hasMore: boolean;
}

export interface ComparePayload {
  fileId: number;
  fileName: string;
  fileMissing: boolean;
  diskHash: string | null;
  cards: CompareCardData[];
}

export type RestoreResult =
  | { status: "restored"; newHash: string; byteLen: number; backupStored: boolean }
  | { status: "conflict"; diskHash: string; diskContent: string | null }
  | { status: "needsConfirmRecreate" };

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
