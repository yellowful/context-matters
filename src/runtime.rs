use crate::{
    domain::{
        AppError, CompactRisk, ContextBreakdown, ExportFormat, Preferences, SourceKind,
        SourceState, SourceStatus, Theme, ThreadPage, ThreadSummary,
    },
    export::{build_export, render_json, render_markdown},
    index::Store,
    sources::{
        analyze_thread_breakdown, detect_default_root, load_thread_messages, scan_source,
        watch_path,
    },
};
use chrono::Utc;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    SourceStatusChanged {
        source: SourceKind,
        status: SourceStatus,
    },
    ThreadsInvalidated {
        source: SourceKind,
        revision: u64,
    },
    SnapshotUpdated {
        source: SourceKind,
        revision: u64,
    },
    PreferencesUpdated(Preferences),
    CompactAlert {
        source: SourceKind,
        thread_id: String,
        title: String,
        percent: f64,
        turns_left: Option<u32>,
    },
}

pub type EventSink = Arc<dyn Fn(RuntimeEvent) + Send + Sync>;

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

pub struct Inner {
    pub(crate) store: Store,
    pub(crate) data: RwLock<HashMap<SourceKind, Snapshot>>,
    pub(crate) preferences: RwLock<Preferences>,
    watchers: Mutex<HashMap<SourceKind, RecommendedWatcher>>,
    notified_threads: Mutex<HashSet<(SourceKind, String)>>,
    initialized_sources: Mutex<HashSet<SourceKind>>,
    on_event: EventSink,
}

#[derive(Clone)]
pub struct Snapshot {
    pub status: SourceStatus,
    pub threads: Vec<ThreadSummary>,
}

impl AppState {
    pub fn new(
        store: Store,
        preferences: Preferences,
        mut cached_threads: HashMap<SourceKind, Vec<ThreadSummary>>,
        on_event: EventSink,
    ) -> Self {
        let mut data = HashMap::new();
        for source in SourceKind::ALL {
            let root = preferences.root_for(source).map(str::to_owned);
            let threads = cached_threads.remove(&source).unwrap_or_default();
            let status = SourceStatus {
                state: if root.is_some() {
                    SourceState::Indexing
                } else {
                    SourceState::NotConfigured
                },
                root,
                thread_count: threads.iter().filter(|t| !t.is_subagent()).count(),
                scanned_files: 0,
                unreadable_files: 0,
                last_scan_at: None,
                message: None,
                revision: 0,
            };
            data.insert(source, Snapshot { status, threads });
        }
        Self {
            inner: Arc::new(Inner {
                store,
                data: RwLock::new(data),
                preferences: RwLock::new(preferences),
                watchers: Mutex::new(HashMap::new()),
                notified_threads: Mutex::new(HashSet::new()),
                initialized_sources: Mutex::new(HashSet::new()),
                on_event,
            }),
        }
    }

    pub fn active_source(&self) -> SourceKind {
        self.preferences().active_source
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_for(self.active_source())
    }

    pub fn snapshot_for(&self, source: SourceKind) -> Snapshot {
        self.inner
            .data
            .read()
            .expect("state lock poisoned")
            .get(&source)
            .cloned()
            .expect("all sources initialized")
    }

    pub fn preferences(&self) -> Preferences {
        self.inner
            .preferences
            .read()
            .expect("preferences lock poisoned")
            .clone()
    }

    pub fn set_preferences(&self, preferences: Preferences) -> Result<(), AppError> {
        self.inner.store.save_preferences(&preferences)?;
        *self
            .inner
            .preferences
            .write()
            .expect("preferences lock poisoned") = preferences.clone();
        (self.inner.on_event)(RuntimeEvent::PreferencesUpdated(preferences));
        Ok(())
    }

    pub fn set_active_source(&self, source: SourceKind) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        if preferences.active_source == source {
            return Ok(preferences);
        }
        preferences.active_source = source;
        self.set_preferences(preferences.clone())?;
        Ok(preferences)
    }

    pub fn list_threads(
        &self,
        query: &str,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<ThreadPage, AppError> {
        let snapshot = self.snapshot();
        let query = query.trim().to_lowercase();
        let offset = cursor
            .unwrap_or("0")
            .parse::<usize>()
            .map_err(|_| AppError::new("invalid_cursor", "分頁游標無效。"))?;
        let limit = limit.clamp(1, 200);
        let matches: Vec<_> = snapshot
            .threads
            .into_iter()
            .filter(|thread| {
                if query.is_empty() {
                    !thread.is_subagent()
                } else {
                    thread.id.to_lowercase().contains(&query)
                        || thread
                            .title
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query)
                        || thread
                            .subagent_role
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query)
                        || thread
                            .cwd
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query)
                        || thread
                            .project
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query)
                        || thread
                            .model
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query)
                }
            })
            .collect();
        let items = matches.iter().skip(offset).take(limit).cloned().collect();
        let next_offset = offset.saturating_add(limit);
        Ok(ThreadPage {
            items,
            next_cursor: (next_offset < matches.len()).then(|| next_offset.to_string()),
            revision: snapshot.status.revision,
        })
    }

    pub fn get_thread_snapshot(
        &self,
        source: SourceKind,
        thread_id: &str,
    ) -> Option<ThreadSummary> {
        self.snapshot_for(source)
            .threads
            .into_iter()
            .find(|thread| thread.id == thread_id)
    }

    pub fn subagents_for(&self, source: SourceKind, parent_id: &str) -> Vec<ThreadSummary> {
        let mut subagents: Vec<ThreadSummary> = self
            .snapshot_for(source)
            .threads
            .into_iter()
            .filter(|thread| thread.parent_id.as_deref() == Some(parent_id))
            .collect();
        subagents.sort_by(|left, right| {
            right
                .last_event_at
                .cmp(&left.last_event_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        subagents
    }

    pub fn pinned_thread(&self) -> Option<ThreadSummary> {
        let prefs = self.preferences();
        let pinned_id = prefs.pinned_thread_id.as_deref()?;
        let source = prefs.pinned_source.unwrap_or(SourceKind::Codex);
        if !prefs.is_source_enabled(source) {
            return None;
        }
        self.get_thread_snapshot(source, pinned_id)
    }

    pub fn pinned_percent_label(&self) -> Option<String> {
        let thread = self.pinned_thread()?;
        let percent = thread.estimated_percent?;
        let threshold = self.preferences().compact_threshold_for(thread.source);
        if thread.compact_risk(threshold) == CompactRisk::Imminent {
            Some(format!("⚠ {percent:.0}%"))
        } else {
            Some(format!("{percent:.0}%"))
        }
    }

    pub fn load_thread_breakdown(&self, thread: &ThreadSummary) -> Option<ContextBreakdown> {
        let root_str = self
            .preferences()
            .root_for(thread.source)
            .map(str::to_owned)?;
        analyze_thread_breakdown(thread.source, std::path::Path::new(&root_str), thread)
    }

    pub fn export_thread(
        &self,
        thread: &ThreadSummary,
        format: ExportFormat,
        include_tools: bool,
        dest: &std::path::Path,
    ) -> Result<(), AppError> {
        let root_str = self
            .preferences()
            .root_for(thread.source)
            .map(str::to_owned)
            .ok_or_else(|| AppError::new("source_missing", "找不到此對話對應的資料目錄。"))?;
        let root = std::path::Path::new(&root_str);
        let messages = load_thread_messages(thread.source, root, thread)?;
        let breakdown = analyze_thread_breakdown(thread.source, root, thread);
        let export = build_export(thread, breakdown, messages);
        let content = match format {
            ExportFormat::Markdown => render_markdown(&export, include_tools),
            ExportFormat::Json => render_json(&export)?,
        };
        fs::write(dest, content)?;
        Ok(())
    }

    pub fn set_source_root(
        &self,
        source: SourceKind,
        path: PathBuf,
    ) -> Result<SourceStatus, AppError> {
        if !path.is_absolute() {
            return Err(AppError::new("invalid_source", "資料目錄必須是絕對路徑。"));
        }
        let canonical = fs::canonicalize(&path)
            .map_err(|_| AppError::new("source_unreadable", "資料目錄不存在或無法讀取。"))?;
        scan_source(source, &canonical)?;
        let mut preferences = self.preferences();
        preferences.set_root_for(source, Some(canonical.to_string_lossy().into_owned()));
        self.set_preferences(preferences)?;
        self.rescan_and_publish(source)?;
        self.start_watcher(source)?;
        Ok(self.snapshot_for(source).status)
    }

    pub fn set_pinned_thread(
        &self,
        source: Option<SourceKind>,
        thread_id: Option<String>,
    ) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        preferences.pinned_source = if thread_id.is_some() { source } else { None };
        preferences.pinned_thread_id = thread_id;
        self.set_preferences(preferences.clone())?;
        Ok(preferences)
    }

    pub fn set_theme(&self, theme: Theme) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        preferences.theme = theme;
        self.set_preferences(preferences.clone())?;
        Ok(preferences)
    }

    pub fn set_notifications_enabled(&self, enabled: bool) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        preferences.notifications_enabled = enabled;
        self.set_preferences(preferences.clone())?;
        Ok(preferences)
    }

    pub fn set_compact_threshold(
        &self,
        source: SourceKind,
        threshold: f64,
    ) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        preferences.set_compact_threshold_for(source, threshold);
        self.set_preferences(preferences.clone())?;
        Ok(preferences)
    }

    pub fn set_source_enabled(
        &self,
        source: SourceKind,
        enabled: bool,
    ) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
        if !preferences.set_source_enabled(source, enabled) {
            return Ok(preferences);
        }
        if enabled && preferences.root_for(source).is_none() {
            if let Some(candidate) = detect_default_root(source) {
                preferences.set_root_for(source, Some(candidate.to_string_lossy().into_owned()));
            }
        }
        let has_root = preferences.root_for(source).is_some();
        self.set_preferences(preferences.clone())?;
        if enabled {
            if has_root {
                let bg_state = self.clone();
                std::thread::spawn(move || {
                    let _ = bg_state.rescan_and_publish(source);
                });
                let _ = self.start_watcher(source);
            }
        } else {
            self.stop_watcher(source);
        }
        Ok(preferences)
    }

    pub fn stop_watcher(&self, source: SourceKind) {
        self.inner
            .watchers
            .lock()
            .expect("watcher lock poisoned")
            .remove(&source);
    }

    pub fn rescan_and_publish(&self, source: SourceKind) -> Result<(), AppError> {
        rescan_inner(&self.inner, source)
    }

    pub fn start_watcher(&self, source: SourceKind) -> Result<(), AppError> {
        let inner = Arc::clone(&self.inner);
        let root = inner
            .preferences
            .read()
            .expect("preferences lock poisoned")
            .root_for(source)
            .map(PathBuf::from);
        let Some(root) = root else {
            return Ok(());
        };
        let target = watch_path(source, &root);
        let (sender, receiver) = mpsc::channel::<()>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok() {
                    sender.send(()).ok();
                }
            })
            .map_err(|error| AppError::new("watcher_error", error.to_string()))?;
        watcher
            .watch(&target, RecursiveMode::Recursive)
            .map_err(|error| AppError::new("watcher_error", error.to_string()))?;
        inner
            .watchers
            .lock()
            .expect("watcher lock poisoned")
            .insert(source, watcher);

        std::thread::spawn(move || {
            while receiver.recv().is_ok() {
                let started = Instant::now();
                while started.elapsed() < Duration::from_secs(2) {
                    if receiver.recv_timeout(Duration::from_millis(300)).is_err() {
                        break;
                    }
                }
                let _ = rescan_inner(&inner, source);
            }
        });
        Ok(())
    }
}

fn rescan_inner(inner: &Arc<Inner>, source: SourceKind) -> Result<(), AppError> {
    let root_str = inner
        .preferences
        .read()
        .expect("preferences lock poisoned")
        .root_for(source)
        .map(str::to_owned);
    let Some(root_str) = root_str else {
        return Err(AppError::new("source_not_configured", "尚未設定資料來源。"));
    };
    let root = PathBuf::from(&root_str);
    {
        let mut data = inner.data.write().expect("state lock poisoned");
        let snapshot = data.get_mut(&source).expect("source initialized");
        snapshot.status.state = SourceState::Indexing;
        snapshot.status.message = None;
        snapshot.status.revision += 1;
        let status = snapshot.status.clone();
        drop(data);
        (inner.on_event)(RuntimeEvent::SourceStatusChanged { source, status });
    }

    match scan_source(source, &root) {
        Ok(result) => {
            let current_root = inner
                .preferences
                .read()
                .expect("preferences lock poisoned")
                .root_for(source)
                .map(str::to_owned);
            if current_root.as_deref() != Some(root_str.as_str()) {
                return Ok(());
            }
            let alerts = evaluate_compact_alerts(inner, source, &result.threads);
            inner.store.replace_threads(source, &result.threads)?;
            let mut data = inner.data.write().expect("state lock poisoned");
            let snapshot = data.get_mut(&source).expect("source initialized");
            snapshot.threads = result.threads;
            snapshot.status = SourceStatus {
                root: Some(root_str),
                state: SourceState::Ready,
                thread_count: snapshot.threads.iter().filter(|t| !t.is_subagent()).count(),
                scanned_files: result.scanned_files,
                unreadable_files: result.unreadable_files,
                last_scan_at: Some(Utc::now().to_rfc3339()),
                message: (result.unreadable_files > 0)
                    .then(|| "部分對話檔案無法讀取，其餘資料仍可使用。".to_owned()),
                revision: snapshot.status.revision + 1,
            };
            let revision = snapshot.status.revision;
            let status = snapshot.status.clone();
            drop(data);
            (inner.on_event)(RuntimeEvent::SourceStatusChanged { source, status });
            (inner.on_event)(RuntimeEvent::ThreadsInvalidated { source, revision });
            (inner.on_event)(RuntimeEvent::SnapshotUpdated { source, revision });
            for alert in alerts {
                (inner.on_event)(alert);
            }
            Ok(())
        }
        Err(error) => {
            let mut data = inner.data.write().expect("state lock poisoned");
            let snapshot = data.get_mut(&source).expect("source initialized");
            snapshot.status.state = SourceState::Error;
            snapshot.status.message = Some(error.message.clone());
            snapshot.status.revision += 1;
            let status = snapshot.status.clone();
            drop(data);
            (inner.on_event)(RuntimeEvent::SourceStatusChanged { source, status });
            Err(error)
        }
    }
}

fn evaluate_compact_alerts(
    inner: &Arc<Inner>,
    source: SourceKind,
    threads: &[ThreadSummary],
) -> Vec<RuntimeEvent> {
    let prefs = inner
        .preferences
        .read()
        .expect("preferences lock poisoned")
        .clone();
    if !prefs.is_source_enabled(source) {
        return Vec::new();
    }
    let threshold = prefs.compact_threshold_for(source);

    let mut initialized = inner
        .initialized_sources
        .lock()
        .expect("initialized lock poisoned");
    let is_first_scan = initialized.insert(source);
    drop(initialized);

    let mut notified = inner
        .notified_threads
        .lock()
        .expect("notified lock poisoned");

    let mut alerts = Vec::new();
    for thread in threads {
        let key = (source, thread.id.clone());
        let risk = thread.compact_risk(threshold);
        match risk {
            CompactRisk::Imminent => {
                let newly_inserted = notified.insert(key);
                if newly_inserted && !is_first_scan && prefs.notifications_enabled {
                    let title = thread
                        .title
                        .clone()
                        .unwrap_or_else(|| "未命名對話".to_owned());
                    alerts.push(RuntimeEvent::CompactAlert {
                        source,
                        thread_id: thread.id.clone(),
                        title,
                        percent: thread.estimated_percent.unwrap_or(threshold),
                        turns_left: thread.estimated_turns_to_threshold(threshold),
                    });
                }
            }
            CompactRisk::Safe => {
                notified.remove(&key);
            }
            CompactRisk::Warning => {}
        }
    }
    alerts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Quality;

    fn make_thread(
        id: &str,
        title: Option<&str>,
        parent_id: Option<&str>,
        subagent_role: Option<&str>,
        last_event_at: &str,
    ) -> ThreadSummary {
        ThreadSummary {
            id: id.to_owned(),
            source: SourceKind::Antigravity,
            model: Some("gemini-4-neon-low".to_owned()),
            plan_model: None,
            title: title.map(str::to_owned),
            cwd: None,
            project: Some("context-matters".to_owned()),
            last_event_at: last_event_at.to_owned(),
            quality: Quality::Available,
            used_tokens: Some(10_000),
            context_window: Some(1_000_000),
            estimated_percent: Some(1.0),
            estimated_remaining: Some(990_000),
            observed_at: Some(last_event_at.to_owned()),
            rollout_count: 1,
            avg_tokens_per_turn: None,
            parent_id: parent_id.map(str::to_owned),
            subagent_role: subagent_role.map(str::to_owned),
        }
    }

    #[test]
    fn list_threads_hides_subagents_when_query_empty_and_subagents_for_sorts_desc() {
        let temp = tempfile::tempdir().expect("temp dir");
        let store = Store::open(&temp.path().join("cache.db")).expect("open store");
        let prefs = Preferences {
            active_source: SourceKind::Antigravity,
            ..Preferences::default()
        };
        let mut cached = HashMap::new();
        cached.insert(
            SourceKind::Antigravity,
            vec![
                make_thread(
                    "main-1",
                    Some("Main Task"),
                    None,
                    None,
                    "2026-12-08T02:00:00Z",
                ),
                make_thread(
                    "sub-old",
                    Some("Old sub"),
                    Some("main-1"),
                    Some("Codebase Researcher"),
                    "2026-12-08T02:01:00Z",
                ),
                make_thread(
                    "sub-new",
                    Some("New sub"),
                    Some("main-1"),
                    Some("Test Runner"),
                    "2026-12-08T02:05:00Z",
                ),
            ],
        );

        let state = AppState::new(store, prefs, cached, Arc::new(|_| {}));

        assert_eq!(
            state
                .snapshot_for(SourceKind::Antigravity)
                .status
                .thread_count,
            1
        );

        let page = state.list_threads("", None, 50).expect("list main");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "main-1");

        let search = state
            .list_threads("researcher", None, 50)
            .expect("search role");
        assert_eq!(search.items.len(), 1);
        assert_eq!(search.items[0].id, "sub-old");

        let subs = state.subagents_for(SourceKind::Antigravity, "main-1");
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].id, "sub-new");
        assert_eq!(subs[1].id, "sub-old");
    }
}
