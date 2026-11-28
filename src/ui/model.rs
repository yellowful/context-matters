use context_matters::{
    domain::{Preferences, SourceState, SourceStatus, Theme, ThreadSummary},
    runtime::{AppState, RuntimeEvent},
};
use gpui::{Context, EventEmitter};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum ModelChanged {
    Updated,
    ThemeChanged(Theme),
}

pub struct MonitorModel {
    pub state: AppState,
    pub status: SourceStatus,
    pub preferences: Preferences,
    pub threads: Vec<ThreadSummary>,
    pub selected_id: Option<String>,
    pub query: String,
    pub loading: bool,
    pub error: Option<String>,
    pub settings_open: bool,
}

impl EventEmitter<ModelChanged> for MonitorModel {}

impl MonitorModel {
    pub fn new(state: AppState) -> Self {
        let snapshot = state.snapshot();
        let preferences = state.preferences();
        let selected_id = snapshot.threads.first().map(|t| t.id.clone());
        Self {
            state,
            status: snapshot.status,
            preferences,
            threads: snapshot.threads,
            selected_id,
            query: String::new(),
            loading: false,
            error: None,
            settings_open: false,
        }
    }

    pub fn selected_thread(&self) -> Option<&ThreadSummary> {
        let id = self.selected_id.as_deref()?;
        self.threads.iter().find(|t| t.id == id)
    }

    pub fn pinned_thread(&self) -> Option<ThreadSummary> {
        self.state.pinned_thread()
    }

    pub fn is_not_configured(&self) -> bool {
        matches!(self.status.state, SourceState::NotConfigured)
    }

    pub fn reload_threads(&mut self, cx: &mut Context<Self>) {
        match self.state.list_threads(&self.query, None, 200) {
            Ok(page) => {
                self.threads = page.items;
                let still_exists = self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| self.threads.iter().any(|t| t.id == id));
                if !still_exists {
                    self.selected_id = self.threads.first().map(|t| t.id.clone());
                }
                self.error = None;
            }
            Err(err) => {
                self.error = Some(err.message);
            }
        }
        cx.emit(ModelChanged::Updated);
        cx.notify();
    }

    pub fn handle_runtime_event(&mut self, event: RuntimeEvent, cx: &mut Context<Self>) {
        match event {
            RuntimeEvent::SourceStatusChanged(status) => {
                if status.revision >= self.status.revision {
                    self.loading = matches!(status.state, SourceState::Indexing);
                    self.status = status;
                }
                cx.emit(ModelChanged::Updated);
                cx.notify();
            }
            RuntimeEvent::ThreadsInvalidated { .. } | RuntimeEvent::SnapshotUpdated { .. } => {
                self.reload_threads(cx);
            }
            RuntimeEvent::PreferencesUpdated(prefs) => {
                let theme = prefs.theme.clone();
                self.preferences = prefs;
                cx.emit(ModelChanged::ThemeChanged(theme));
                cx.notify();
            }
        }
    }

    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query = query;
        if !self.is_not_configured() {
            self.reload_threads(cx);
        } else {
            cx.notify();
        }
    }

    pub fn select_thread(&mut self, id: String, cx: &mut Context<Self>) {
        self.selected_id = Some(id);
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings_open = false;
            cx.notify();
        }
    }

    pub fn toggle_pin(&mut self, thread_id: String, cx: &mut Context<Self>) {
        let next = if self.preferences.pinned_thread_id.as_deref() == Some(thread_id.as_str()) {
            None
        } else {
            Some(thread_id)
        };
        if let Err(err) = self.state.set_pinned_thread(next) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn unpin(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.state.set_pinned_thread(None) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        if let Err(err) = self.state.set_theme(theme) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn set_source_root(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.loading = true;
        self.settings_open = false;
        cx.notify();
        match self.state.set_source_root(path) {
            Ok(status) => {
                self.status = status;
                self.query.clear();
                self.loading = false;
                self.reload_threads(cx);
            }
            Err(err) => {
                self.loading = false;
                self.error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        cx.notify();
        let state = self.state.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = state.rescan_and_publish();
            })
            .detach();
    }
}
