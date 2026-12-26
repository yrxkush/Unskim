export type RenderMode = "markdown" | "plainText";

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
