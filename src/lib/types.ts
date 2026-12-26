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
