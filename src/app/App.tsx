import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  FolderOpen,
  LoaderCircle,
  Pin,
  PinOff,
  RefreshCw,
  Search,
  Settings,
  X,
} from "lucide-react";
import { api } from "@/lib/tauri/client";
import { formatNumber, formatPercent, formatTime } from "@/lib/format";
import type { AppError, Preferences, SourceStatus, ThreadSummary } from "@/lib/tauri/types";

const initialPreferences: Preferences = { sourceRoot: null, pinnedThreadId: null, theme: "system" };

function messageOf(error: unknown): string {
  if (typeof error === "object" && error && "message" in error) return String((error as AppError).message);
  return String(error);
}

function applyTheme(theme: Preferences["theme"]) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
}

export function App() {
  if (new URLSearchParams(window.location.search).get("view") === "quick") {
    return <QuickPanel />;
  }
  return <MainApp />;
}

function MainApp() {
  const [status, setStatus] = useState<SourceStatus | null>(null);
  const [threads, setThreads] = useState<ThreadSummary[]>([]);
  const [preferences, setPreferences] = useState(initialPreferences);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [showDetailMobile, setShowDetailMobile] = useState(false);
  const requestId = useRef(0);

  const selected = useMemo(
    () => threads.find((thread) => thread.id === selectedId) ?? null,
    [selectedId, threads],
  );

  const loadThreads = useCallback(async (search: string) => {
    const id = ++requestId.current;
    try {
      const page = await api.listThreads(search);
      if (id !== requestId.current) return;
      setThreads(page.items);
      setSelectedId((current) => {
        if (current && page.items.some((item) => item.id === current)) return current;
        return page.items[0]?.id ?? null;
      });
      setError(null);
    } catch (cause) {
      if (id === requestId.current) setError(messageOf(cause));
    }
  }, []);

  const refresh = useCallback(async () => {
    try {
      setLoading(true);
      const [nextStatus, nextPreferences] = await Promise.all([
        api.getSourceStatus(),
        api.getPreferences(),
      ]);
      setStatus(nextStatus);
      setPreferences(nextPreferences);
      applyTheme(nextPreferences.theme);
      if (nextStatus.state !== "not_configured") await loadThreads(query);
    } catch (cause) {
      setError(messageOf(cause));
    } finally {
      setLoading(false);
    }
  }, [loadThreads, query]);

  useEffect(() => { void refresh(); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const timeout = window.setTimeout(() => {
      if (status?.state !== "not_configured") void loadThreads(query);
    }, 150);
    return () => window.clearTimeout(timeout);
  }, [loadThreads, query, status?.state]);

  useEffect(() => {
    if (!api.isTauri()) return;
    const unlisteners = Promise.all([
      listen<SourceStatus>("source-status-changed", (event) => {
        setStatus((current) => !current || event.payload.revision >= current.revision ? event.payload : current);
      }),
      listen<{ revision: number }>("threads-invalidated", () => void loadThreads(query)),
      listen<Preferences>("preferences-updated", (event) => {
        setPreferences(event.payload);
        applyTheme(event.payload.theme);
      }),
    ]);
    return () => { void unlisteners.then((items) => items.forEach((unlisten) => unlisten())); };
  }, [loadThreads, query]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        document.getElementById("thread-search")?.focus();
      }
      if (event.key === "Escape") setSettingsOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const chooseSource = async () => {
    try {
      const path = await open({ directory: true, multiple: false, title: "選擇 Codex 資料目錄" });
      if (!path) return;
      setLoading(true);
      const next = await api.setSourceRoot(path);
      setStatus(next);
      await loadThreads("");
    } catch (cause) {
      setError(messageOf(cause));
    } finally {
      setLoading(false);
    }
  };

  const rescan = async () => {
    try {
      setLoading(true);
      setStatus(await api.rescanSource());
      await loadThreads(query);
    } catch (cause) {
      setError(messageOf(cause));
    } finally {
      setLoading(false);
    }
  };

  const togglePinned = async () => {
    if (!selected) return;
    try {
      setPreferences(await api.setPinnedThread(preferences.pinnedThreadId === selected.id ? null : selected.id));
    } catch (cause) {
      setError(messageOf(cause));
    }
  };

  const changeTheme = async (theme: Preferences["theme"]) => {
    applyTheme(theme);
    try {
      setPreferences(await api.updatePreferences({ theme }));
    } catch (cause) {
      setError(messageOf(cause));
    }
  };

  const noSource = status?.state === "not_configured";

  return (
    <div className="app-shell">
      <aside className={`sidebar ${showDetailMobile ? "hidden-mobile" : ""}`}>
        <header className="brand">
          <div>
            <h1>Context Matters</h1>
            <p>Codex context monitor</p>
          </div>
          <button className="icon-button" aria-label="開啟設定" onClick={() => setSettingsOpen((open) => !open)}>
            <Settings size={18} />
          </button>
        </header>

        {!noSource && (
          <>
            <div className="search-wrap">
              <Search size={18} />
              <input
                id="thread-search"
                className="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="搜尋名稱、專案或 ID"
                aria-label="搜尋對話"
              />
              {query && <button className="clear-search" aria-label="清除搜尋" onClick={() => setQuery("")}><X size={16} /></button>}
            </div>
            <div className="status-line">
              <span>{status?.state === "indexing" ? "索引建立中…" : `${threads.length} 個對話`}</span>
              <span>{status?.unreadableFiles ? `${status.unreadableFiles} 個檔案異常` : "唯讀"}</span>
            </div>
          </>
        )}

        {error && <div className="notice" role="alert">{error}</div>}

        <div className="thread-list" role="listbox" aria-label="Codex 對話">
          {threads.map((thread) => (
            <button
              key={thread.id}
              className={`thread-row ${selectedId === thread.id ? "selected" : ""}`}
              onClick={() => { setSelectedId(thread.id); setShowDetailMobile(true); }}
              role="option"
              aria-selected={selectedId === thread.id}
            >
              <span className="thread-title">{thread.title || "未命名對話"}</span>
              <span className="thread-meta">
                <span>{thread.project || "未知專案"}</span>
                <span>{formatPercent(thread.estimatedPercent)}</span>
              </span>
            </button>
          ))}
        </div>
      </aside>

      <main className={`main ${!showDetailMobile && !noSource ? "hidden-mobile" : ""}`}>
        <div className="toolbar">
          {showDetailMobile && <button className="button mobile-only" onClick={() => setShowDetailMobile(false)}><ArrowLeft size={17} />返回</button>}
          {!noSource && <button className="icon-button" aria-label="重新掃描" onClick={() => void rescan()} disabled={loading}><RefreshCw size={17} className={loading ? "animate-spin" : ""} /></button>}
        </div>

        {loading && !status ? (
          <div className="empty"><LoaderCircle className="animate-spin" size={34} /><p>正在讀取本機索引…</p></div>
        ) : noSource ? (
          <div className="empty">
            <FolderOpen size={42} />
            <h2>選擇 Codex 資料目錄</h2>
            <p>資料只會在這台 Mac 上以唯讀方式解析。預設通常位於 ~/.codex。</p>
            <button className="button primary" onClick={() => void chooseSource()}><FolderOpen size={17} />選擇目錄</button>
          </div>
        ) : selected ? (
          <ThreadDetail thread={selected} pinned={preferences.pinnedThreadId === selected.id} onTogglePinned={togglePinned} />
        ) : (
          <div className="empty">
            <Search size={38} />
            <h2>{query ? "沒有符合的對話" : "找不到可辨識的主對話"}</h2>
            <p>{query ? "請修改或清除搜尋條件。" : "可重新掃描，或在設定中選擇其他資料目錄。"}</p>
          </div>
        )}
      </main>

      {settingsOpen && (
        <section className="settings-popover" role="dialog" aria-modal="true" aria-label="設定">
          <h3>設定</h3>
          <button className="button" onClick={() => void chooseSource()}><FolderOpen size={16} />變更資料目錄</button>
          <label>
            外觀
            <select value={preferences.theme} onChange={(event) => void changeTheme(event.target.value as Preferences["theme"])}>
              <option value="system">跟隨系統</option>
              <option value="light">淺色</option>
              <option value="dark">深色</option>
            </select>
          </label>
        </section>
      )}
    </div>
  );
}

function QuickPanel() {
  const [preferences, setPreferences] = useState(initialPreferences);
  const [thread, setThread] = useState<ThreadSummary | null>(null);
  const [status, setStatus] = useState<SourceStatus | null>(null);

  const reload = useCallback(async () => {
    try {
      const [nextPreferences, nextStatus] = await Promise.all([api.getPreferences(), api.getSourceStatus()]);
      setPreferences(nextPreferences);
      setStatus(nextStatus);
      applyTheme(nextPreferences.theme);
      setThread(nextPreferences.pinnedThreadId ? await api.getThreadSnapshot(nextPreferences.pinnedThreadId).catch(() => null) : null);
    } catch {
      setThread(null);
    }
  }, []);

  useEffect(() => {
    void reload();
    const unlisteners = Promise.all([
      listen("snapshot-updated", () => void reload()),
      listen("preferences-updated", () => void reload()),
      listen("source-status-changed", () => void reload()),
    ]);
    return () => { void unlisteners.then((items) => items.forEach((unlisten) => unlisten())); };
  }, [reload]);

  return (
    <main className="quick-shell">
      <header className="quick-header">
        <div><span className="eyebrow">Context Matters</span><h1>{thread?.title || "尚未固定對話"}</h1></div>
        <button className="icon-button" aria-label="關閉面板" onClick={() => void api.hideQuickPanel()}><X size={17} /></button>
      </header>
      {thread ? (
        <>
          <div className="quick-usage"><strong>{formatPercent(thread.estimatedPercent)}</strong><span>Context 佔用估算</span></div>
          <div className="progress" role="progressbar" aria-valuenow={thread.estimatedPercent ?? undefined}>
            <div style={{ width: `${Math.max(0, Math.min(thread.estimatedPercent ?? 0, 100))}%` }} />
          </div>
          <p className="quick-meta">{thread.project || "未知專案"} · {formatTime(thread.observedAt)}</p>
        </>
      ) : (
        <p className="quick-empty">{preferences.pinnedThreadId ? "固定的對話目前無法讀取。" : "請從主視窗選擇並固定一個對話。"}</p>
      )}
      {status?.message && <p className="quick-warning">{status.message}</p>}
      <div className="quick-actions">
        {thread && <button className="button" onClick={() => void api.setPinnedThread(null)}><PinOff size={16} />取消固定</button>}
        <button className="button primary" onClick={() => void api.showMainWindow()}>開啟主視窗</button>
      </div>
    </main>
  );
}

function ThreadDetail({ thread, pinned, onTogglePinned }: { thread: ThreadSummary; pinned: boolean; onTogglePinned: () => void }) {
  const percentWidth = Math.max(0, Math.min(thread.estimatedPercent ?? 0, 100));
  return (
    <article className="detail">
      <div className="eyebrow">{pinned ? "固定追蹤中" : "對話詳情"}</div>
      <h2>{thread.title || "未命名對話"}</h2>
      <p className="path">{thread.cwd || "路徑未知"}</p>
      <div className="usage-header">
        <strong>{formatPercent(thread.estimatedPercent)}</strong>
        <span>Context 佔用估算</span>
      </div>
      <div className="progress" role="progressbar" aria-label="Context 佔用估算" aria-valuenow={thread.estimatedPercent ?? undefined}>
        <div style={{ width: `${percentWidth}%` }} />
      </div>
      <div className="stats">
        <div className="stat"><div className="stat-label">已使用</div><div className="stat-value">{formatNumber(thread.usedTokens)} tokens</div></div>
        <div className="stat"><div className="stat-label">估計剩餘</div><div className="stat-value">{formatNumber(thread.estimatedRemaining)} tokens</div></div>
        <div className="stat"><div className="stat-label">最後回報</div><div className="stat-value">{formatTime(thread.observedAt)}</div></div>
      </div>
      <div className="source-info">
        <div>Thread ID：{thread.id}</div>
        <div>來源：{thread.rolloutCount} 份 rollout · 品質 {thread.quality}</div>
        {thread.estimatedPercent != null && thread.estimatedPercent > 100 && <div>注意：回報量超過模型窗口，數值保留原始比例，長條限制為 100%。</div>}
      </div>
      <button className={`button ${pinned ? "" : "primary"}`} onClick={onTogglePinned} style={{ marginTop: 24 }}>
        {pinned ? <PinOff size={17} /> : <Pin size={17} />}{pinned ? "取消固定" : "固定追蹤"}
      </button>
    </article>
  );
}
