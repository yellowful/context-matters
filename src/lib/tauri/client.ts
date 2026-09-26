import { invoke } from "@tauri-apps/api/core";
import type { Preferences, SourceStatus, ThreadPage, ThreadSummary } from "./types";

const isTauri = () => "__TAURI_INTERNALS__" in window;

const unavailable = (): never => {
  throw { code: "desktop_required", message: "請使用 Tauri 桌面視窗啟動應用程式。" };
};

export const api = {
  isTauri,
  getSourceStatus: () => isTauri() ? invoke<SourceStatus>("get_source_status") : unavailable(),
  setSourceRoot: (path: string) => invoke<SourceStatus>("set_source_root", { path }),
  rescanSource: () => invoke<SourceStatus>("rescan_source"),
  listThreads: (query = "", cursor: string | null = null, limit = 100) =>
    invoke<ThreadPage>("list_threads", { query, cursor, limit }),
  getThreadSnapshot: (threadId: string) =>
    invoke<ThreadSummary>("get_thread_snapshot", { threadId }),
  getPreferences: () => invoke<Preferences>("get_preferences"),
  updatePreferences: (patch: Partial<Preferences>) =>
    invoke<Preferences>("update_preferences", { patch }),
  setPinnedThread: (threadId: string | null) =>
    invoke<Preferences>("set_pinned_thread", { threadId }),
  showMainWindow: () => invoke<void>("show_main_window"),
  hideQuickPanel: () => invoke<void>("hide_quick_panel"),
};
