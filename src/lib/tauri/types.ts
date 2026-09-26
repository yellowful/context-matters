export type Quality = "available" | "unknown" | "partial" | "unreadable";

export interface SourceStatus {
  root: string | null;
  state: "not_configured" | "indexing" | "ready" | "error";
  threadCount: number;
  scannedFiles: number;
  unreadableFiles: number;
  lastScanAt: string | null;
  message: string | null;
  revision: number;
}

export interface ThreadSummary {
  id: string;
  title: string | null;
  cwd: string | null;
  project: string | null;
  lastEventAt: string;
  quality: Quality;
  usedTokens: number | null;
  contextWindow: number | null;
  estimatedPercent: number | null;
  estimatedRemaining: number | null;
  observedAt: string | null;
  rolloutCount: number;
}

export interface ThreadPage {
  items: ThreadSummary[];
  nextCursor: string | null;
  revision: number;
}

export interface Preferences {
  sourceRoot: string | null;
  pinnedThreadId: string | null;
  theme: "system" | "light" | "dark";
}

export interface AppError {
  code: string;
  message: string;
}

