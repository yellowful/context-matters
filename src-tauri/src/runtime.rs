use crate::{
    domain::{AppError, Preferences, SourceState, SourceStatus, ThreadSummary},
    index::Store,
    sources::scan_source,
};
use chrono::Utc;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

pub struct Inner {
    pub(crate) store: Store,
    pub(crate) data: RwLock<Snapshot>,
    pub(crate) preferences: RwLock<Preferences>,
    watcher: Mutex<Option<RecommendedWatcher>>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub status: SourceStatus,
    pub threads: Vec<ThreadSummary>,
}

impl AppState {
    pub fn new(store: Store, preferences: Preferences, cached_threads: Vec<ThreadSummary>) -> Self {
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
            }),
        }
    }

    pub fn shared(&self) -> Arc<Inner> {
        Arc::clone(&self.inner)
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
            .expect("preferences lock poisoned") = preferences;
        Ok(())
    }
}

pub fn rescan_and_publish(app: &AppHandle, state: &AppState) -> Result<(), AppError> {
    rescan_inner(app, &state.inner)
}

fn rescan_inner(app: &AppHandle, inner: &Arc<Inner>) -> Result<(), AppError> {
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
        app.emit("source-status-changed", &data.status).ok();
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
            app.emit("source-status-changed", &data.status).ok();
            app.emit(
                "threads-invalidated",
                serde_json::json!({ "revision": data.status.revision }),
            )
            .ok();
            app.emit(
                "snapshot-updated",
                serde_json::json!({ "revision": data.status.revision }),
            )
            .ok();
            drop(data);
            crate::desktop::update_tray_title(app, inner);
            Ok(())
        }
        Err(error) => {
            let mut data = inner.data.write().expect("state lock poisoned");
            data.status.state = SourceState::Error;
            data.status.message = Some(error.message.clone());
            data.status.revision += 1;
            app.emit("source-status-changed", &data.status).ok();
            Err(error)
        }
    }
}

pub fn start_watcher(app: AppHandle, inner: Arc<Inner>) -> Result<(), AppError> {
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
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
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
            let _ = rescan_inner(&app, &inner);
        }
    });
    Ok(())
}
