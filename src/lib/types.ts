export type RenderMode = "markdown" | "plainText";

export type FileStatus = "unread" | "changed" | "read";

export interface Heading {
  level: number;
  text: string;
  slug?: string;
  line?: number;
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
  hasMath?: boolean;
  frontMatter?: string | null;
  localImages: LocalImageRef[];
  blockedRemoteImages: number;
  wordCount?: number;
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

export interface FolderImportCandidate {
  id: number;
  name: string;
  hasMarkdown: boolean;
  preselected: boolean;
  skipReason: string | null;
}

export interface DiscoverProjectsResponse {
  batchId: number;
  parentName: string;
  candidates: FolderImportCandidate[];
}

export interface ImportIssue {
  name: string;
  reason: string;
}

export interface ImportProgressPayload {
  status: "running" | "done" | "cancelled";
  index: number;
  total: number;
  currentName: string | null;
  added: number;
  skipped: number;
  failed: number;
  skippedDetails: ImportIssue[];
  failedDetails: ImportIssue[];
  canRetry: boolean;
}

export interface TimelineVersion {
  id: number;
  prevVersionId: number | null;
  versionNumber: number;
  createdAt: number;
  source: "app" | "outside";
  addedLines: number;
  removedLines: number;
}

export interface TimelineEntry {
  fileId: number;
  projectId: number;
  projectName: string;
  relPath: string;
  fileName: string;
  modifiedAt: number;
  status: FileStatus;
  diffAdded: number;
  diffRemoved: number;
  changeCount: number;
  versions: TimelineVersion[];
}

export type TriageLevel = "none" | "fyi" | "decision";
export type ReviewState = "none" | "awaiting" | "approved" | "changes_requested";
export type ProvenanceSource = "frontmatter" | "sidecar" | "cli" | "inferred";

export interface ProvenanceSummary {
  agent: string | null;
  gitBranch: string | null;
  sessionShort: string | null;
}

export interface ProvenanceRecord {
  id: number;
  fileId: number;
  agent: string | null;
  repoName: string | null;
  gitBranch: string | null;
  sessionId: string | null;
  promptSummary: string | null;
  source: ProvenanceSource;
  contentHash: string | null;
  createdAt: number;
}

export type RealitySeverity =
  | "missingPath"
  | "unresolvedName"
  | "ambiguousPath"
  | "lineOutOfRange"
  | "outOfRoot"
  | "unknownScript"
  | "unknownSymbol";

export interface RealityFinding {
  severity: RealitySeverity;
  token: string;
  line: number;
  message: string;
  suggestion: string | null;
}

export interface RealityReport {
  contentHash: string;
  repoStamp: string;
  findings: RealityFinding[];
  missingPaths: number;
  unresolvedNames?: number;
  ambiguousPaths?: number;
  lineErrors: number;
  unknownScripts: number;
  unknownSymbols: number;
  symbolsSkipped: string | null;
  checkedAt: number;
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
  previewText?: string;
  archived?: boolean;
  pinned?: boolean;
  triageLevel?: TriageLevel;
  triageReason?: string | null;
  triageOverride?: TriageLevel | null;
  reviewState?: ReviewState;
  stackKey?: string | null;
  stackRank?: number;
  tags?: string[];
  provenance?: ProvenanceSummary | null;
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

export interface HunkPatch {
  hunkIndex: number;
  oldStart: number;
  oldLen: number;
  newStart: number;
  newLen: number;
  oldLines: string[];
  addedLines: number;
  removedLines: number;
}

export interface DocumentDiff {
  lines: DiffLine[];
  splitRows: SplitDiffRow[];
  hunks?: HunkPatch[];
  addedLines: number;
  removedLines: number;
  hunkCount: number;
  whitespaceOnly?: boolean;
  notice?: string | null;
}

export type SectionChangeKind =
  | "unchanged"
  | "moved"
  | "edited"
  | "movedAndEdited"
  | "renamed"
  | "rewritten"
  | "added"
  | "removed";

export interface SectionDiffItem {
  id: number;
  kind: SectionChangeKind;
  heading: string;
  oldHeading: string | null;
  level: number;
  oldIndex: number | null;
  newIndex: number | null;
  oldLineStart: number | null;
  newLineStart: number | null;
  similarity: number;
  addedLines: number;
  removedLines: number;
  oldText: string;
  newText: string;
  lineDiff: DocumentDiff | null;
}

export interface SectionDiffReport {
  sections: SectionDiffItem[];
  fellBackToLineDiff: boolean;
  fallbackReason: string | null;
  movedCount: number;
  editedCount: number;
  addedCount: number;
  removedCount: number;
  unchangedCount: number;
}

export type RevertHunkResponse =
  | { status: "reverted"; newHash: string; byteLen: number; backupStored: boolean }
  | { status: "conflict"; diskHash: string; diskContent: string | null }
  | { status: "needsConfirmNoBackup" };

export interface ActiveReviewInfo {
  requestId: string;
  fileId: number;
  agent: string | null;
  promptSummary: string | null;
}

export interface CliStatusInfo {
  running: boolean;
  transport: string;
  socketPath: string;
  activeReviews: number;
  cliInstalled: boolean;
  installPath: string;
  bundledCliFound: boolean;
}

export interface IndexedOpenResult {
  indexedFileId: number;
  document: RenderedDocument;
  diff: DocumentDiff | null;
  diskHash?: string | null;
  provenance?: ProvenanceRecord[];
}

export interface IndexedReloadResult {
  status: "unchanged" | "missing" | "updated";
  document: RenderedDocument | null;
  diff: DocumentDiff | null;
  diskHash?: string | null;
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

export type SortMode = "date" | "name";
export type SidebarStyle = "classic" | "combined";
export type RowDensity = "comfortable" | "compact";
export type DocFont = "serif" | "sans";
export type LineWidth = 60 | 72 | 84;

export interface AppSettings {
  sidebarWidth: number;
  fontSize: number;
  editorCommand: string;
  autoHideSidebar: boolean;
  sidebarStyle: SidebarStyle;
  rowDensity: RowDensity;
  showPaneNavigator: boolean;
  sameTextSize: boolean;
  sortBy: SortMode;
  docFont: DocFont;
  lineWidth: LineWidth;
}

export interface OpenPanesState {
  fileIds: number[];
  focusedFileId: number | null;
  minimizedFileIds: number[];
}

export interface IndexedFileChangedPayload {
  fileId: number;
  missing: boolean;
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

export interface DocumentPaneState {
  paneId: string;
  indexedFileId: number | null;
  sessionFileId: number | null;
  projectName: string;
  relPath: string;
  fileName: string;
  document: RenderedDocument | null;
  diff: DocumentDiff | null;
  showDiff: boolean;
  activeHunk: number;
  expandedDiffRuns: number[];
  comments: CommentRow[];
  showComments: boolean;
  commentDraft: {
    quote: string;
    lineStart: number | null;
    lineEnd: number | null;
    body: string;
  } | null;
  selectedDiffRange: { startIdx: number; endIdx: number } | null;
  scrollTop: number;
  navHistory: number[];
  navIndex: number;
  fileMissing: boolean;
  errorMsg: string | null;
  loading: boolean;
  editMode: boolean;
  editorSource: EditableSource | null;
  editorCurrentText: string;
  editorDirty: boolean;
  editorSaving: boolean;
  editorConflict: { diskHash: string; diskContent: string | null } | null;
  editorSaveError: string | null;
  editorNotice: string | null;
  editorShowPreview: boolean;
  editorPreviewDoc: RenderedDocument | null;
  editorSavedSinceOpen: boolean;
  visibleMarkedRead: boolean;
  diskHash?: string | null;
  fontSize?: number;
  showOutline?: boolean;
  provenance?: ProvenanceRecord[];
  realityReport?: RealityReport | null;
  realityLoading?: boolean;
  showReality?: boolean;
  pendingJumpLine?: number | null;
  diffViewMode?: "lines" | "split" | "sections";
  sectionDiff?: SectionDiffReport | null;
  sectionDiffLoading?: boolean;
  activeReview?: ActiveReviewInfo | null;
  reviewSubmitting?: boolean;
  revertingHunk?: boolean;
}
