use crate::{
    domain::{AppError, Preferences, SourceState, SourceStatus, Theme, ThreadPage, ThreadSummary},
    index::Store,
    sources::scan_source,
};
use chrono::Utc;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    fs,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    SourceStatusChanged(SourceStatus),
    ThreadsInvalidated { revision: u64 },
    SnapshotUpdated { revision: u64 },
    PreferencesUpdated(Preferences),
}

pub type EventSink = Arc<dyn Fn(RuntimeEvent) + Send + Sync>;

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

pub struct Inner {
    pub(crate) store: Store,
    pub(crate) data: RwLock<Snapshot>,
    pub(crate) preferences: RwLock<Preferences>,
    watcher: Mutex<Option<RecommendedWatcher>>,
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
        cached_threads: Vec<ThreadSummary>,
        on_event: EventSink,
    ) -> Self {
        let configured = preferences.source_root.is_some();
        let status = SourceStatus {
            root: preferences.source_root.clone(),
            state: if configured {
                SourceState::Indexing
            } else {
                SourceState::NotConfigured
            },
            thread_count: cached_threads.len(),
            scanned_files: 0,
            unreadable_files: 0,
            last_scan_at: None,
            message: None,
            revision: 0,
        };
        Self {
            inner: Arc::new(Inner {
                store,
                data: RwLock::new(Snapshot {
                    status,
                    threads: cached_threads,
                }),
                preferences: RwLock::new(preferences),
                watcher: Mutex::new(None),
                on_event,
            }),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.data.read().expect("state lock poisoned").clone()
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
                query.is_empty()
                    || thread.id.to_lowercase().contains(&query)
                    || thread
                        .title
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

    pub fn get_thread_snapshot(&self, thread_id: &str) -> Option<ThreadSummary> {
        self.snapshot()
            .threads
            .into_iter()
            .find(|thread| thread.id == thread_id)
    }

    pub fn pinned_thread(&self) -> Option<ThreadSummary> {
        let pinned_id = self.preferences().pinned_thread_id?;
        self.get_thread_snapshot(&pinned_id)
    }

    pub fn pinned_percent_label(&self) -> Option<String> {
        self.pinned_thread()
            .and_then(|thread| thread.estimated_percent)
            .map(|percent| format!("{percent:.0}%"))
    }

    pub fn set_source_root(&self, path: PathBuf) -> Result<SourceStatus, AppError> {
        if !path.is_absolute() {
            return Err(AppError::new("invalid_source", "資料目錄必須是絕對路徑。"));
        }
        let canonical = fs::canonicalize(&path)
            .map_err(|_| AppError::new("source_unreadable", "資料目錄不存在或無法讀取。"))?;
        scan_source(&canonical)?;
        let mut preferences = self.preferences();
        preferences.source_root = Some(canonical.to_string_lossy().into_owned());
        self.set_preferences(preferences)?;
        self.rescan_and_publish()?;
        self.start_watcher()?;
        Ok(self.snapshot().status)
    }

    pub fn set_pinned_thread(&self, thread_id: Option<String>) -> Result<Preferences, AppError> {
        let mut preferences = self.preferences();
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

    pub fn rescan_and_publish(&self) -> Result<(), AppError> {
        rescan_inner(&self.inner)
    }

    pub fn start_watcher(&self) -> Result<(), AppError> {
        let inner = Arc::clone(&self.inner);
        let source = inner
            .preferences
            .read()
            .expect("preferences lock poisoned")
            .source_root
            .clone();
        let Some(source) = source else {
            return Ok(());
        };
        let watch_path = PathBuf::from(source).join("sessions");
        let (sender, receiver) = mpsc::channel::<()>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok() {
                    sender.send(()).ok();
                }
            })
            .map_err(|error| AppError::new("watcher_error", error.to_string()))?;
        watcher
            .watch(&watch_path, RecursiveMode::Recursive)
            .map_err(|error| AppError::new("watcher_error", error.to_string()))?;
        *inner.watcher.lock().expect("watcher lock poisoned") = Some(watcher);

        std::thread::spawn(move || {
            while receiver.recv().is_ok() {
                let started = Instant::now();
                while started.elapsed() < Duration::from_secs(2) {
                    if receiver.recv_timeout(Duration::from_millis(300)).is_err() {
                        break;
                    }
                }
                let _ = rescan_inner(&inner);
            }
        });
        Ok(())
    }
}

fn rescan_inner(inner: &Arc<Inner>) -> Result<(), AppError> {
    let source = inner
        .preferences
        .read()
        .expect("preferences lock poisoned")
        .source_root
        .clone();
    let Some(source) = source else {
        return Err(AppError::new("source_not_configured", "尚未設定資料來源。"));
    };
    let root = PathBuf::from(&source);
    {
        let mut data = inner.data.write().expect("state lock poisoned");
        data.status.state = SourceState::Indexing;
        data.status.message = None;
        data.status.revision += 1;
        (inner.on_event)(RuntimeEvent::SourceStatusChanged(data.status.clone()));
    }

    match scan_source(&root) {
        Ok(result) => {
            let current_source = inner
                .preferences
                .read()
                .expect("preferences lock poisoned")
                .source_root
                .clone();
            if current_source.as_deref() != Some(source.as_str()) {
                return Ok(());
            }
            inner.store.replace_threads(&result.threads)?;
            let mut data = inner.data.write().expect("state lock poisoned");
            data.threads = result.threads;
            data.status = SourceStatus {
                root: Some(source),
                state: SourceState::Ready,
                thread_count: data.threads.len(),
                scanned_files: result.scanned_files,
                unreadable_files: result.unreadable_files,
                last_scan_at: Some(Utc::now().to_rfc3339()),
                message: (result.unreadable_files > 0)
                    .then(|| "部分 rollout 無法讀取，其餘資料仍可使用。".to_owned()),
                revision: data.status.revision + 1,
            };
            let revision = data.status.revision;
            let status = data.status.clone();
            drop(data);
            (inner.on_event)(RuntimeEvent::SourceStatusChanged(status));
            (inner.on_event)(RuntimeEvent::ThreadsInvalidated { revision });
            (inner.on_event)(RuntimeEvent::SnapshotUpdated { revision });
            Ok(())
        }
        Err(error) => {
            let mut data = inner.data.write().expect("state lock poisoned");
            data.status.state = SourceState::Error;
            data.status.message = Some(error.message.clone());
            data.status.revision += 1;
            let status = data.status.clone();
            drop(data);
            (inner.on_event)(RuntimeEvent::SourceStatusChanged(status));
            Err(error)
        }
    }
}
