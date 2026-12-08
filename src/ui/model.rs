use context_matters::{
    domain::{
        ContextBreakdown, Preferences, SourceKind, SourceState, SourceStatus, Theme, ThreadSummary,
    },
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
    pub active_subagent_id: Option<String>,
    pub selected_breakdown: Option<ContextBreakdown>,
    breakdown_key: Option<(SourceKind, String, Option<String>)>,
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
        let threads: Vec<ThreadSummary> = snapshot
            .threads
            .into_iter()
            .filter(|t| !t.is_subagent())
            .collect();
        let selected_id = threads.first().map(|t| t.id.clone());
        Self {
            state,
            status: snapshot.status,
            preferences,
            threads,
            selected_id,
            active_subagent_id: None,
            selected_breakdown: None,
            breakdown_key: None,
            query: String::new(),
            loading: false,
            error: None,
            settings_open: false,
        }
    }

    pub fn active_source(&self) -> SourceKind {
        self.preferences.active_source
    }

    pub fn selected_thread(&self) -> Option<&ThreadSummary> {
        let id = self.selected_id.as_deref()?;
        self.threads.iter().find(|t| t.id == id)
    }

    pub fn active_detail_thread(&self) -> Option<ThreadSummary> {
        if let Some(sub_id) = self.active_subagent_id.as_deref() {
            if let Some(sub) = self.state.get_thread_snapshot(self.active_source(), sub_id) {
                return Some(sub);
            }
        }
        self.selected_thread().cloned()
    }

    pub fn subagents_for_selected(&self) -> Vec<ThreadSummary> {
        let Some(parent_id) = self.selected_id.as_deref() else {
            return Vec::new();
        };
        self.subagents_for_thread(parent_id)
    }

    pub fn subagents_for_thread(&self, thread_id: &str) -> Vec<ThreadSummary> {
        self.state.subagents_for(self.active_source(), thread_id)
    }

    pub fn pinned_thread(&self) -> Option<ThreadSummary> {
        self.state.pinned_thread()
    }

    pub fn is_pinned(&self, source: SourceKind, thread_id: &str) -> bool {
        self.preferences.pinned_thread_id.as_deref() == Some(thread_id)
            && self.preferences.pinned_source.unwrap_or(SourceKind::Codex) == source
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
                    self.active_subagent_id = None;
                }
                self.error = None;
            }
            Err(err) => {
                self.error = Some(err.message);
            }
        }
        self.refresh_selected_breakdown(cx);
        cx.emit(ModelChanged::Updated);
        cx.notify();
    }

    pub fn handle_runtime_event(&mut self, event: RuntimeEvent, cx: &mut Context<Self>) {
        match event {
            RuntimeEvent::SourceStatusChanged { source, status } => {
                if source == self.active_source() && status.revision >= self.status.revision {
                    self.loading = matches!(status.state, SourceState::Indexing);
                    self.status = status;
                }
                cx.emit(ModelChanged::Updated);
                cx.notify();
            }
            RuntimeEvent::ThreadsInvalidated { source, .. }
            | RuntimeEvent::SnapshotUpdated { source, .. } => {
                if source == self.active_source() {
                    self.reload_threads(cx);
                } else {
                    cx.emit(ModelChanged::Updated);
                    cx.notify();
                }
            }
            RuntimeEvent::PreferencesUpdated(prefs) => {
                let source_changed = prefs.active_source != self.preferences.active_source;
                let theme = prefs.theme.clone();
                self.preferences = prefs;
                if source_changed {
                    let snapshot = self.state.snapshot();
                    self.status = snapshot.status;
                    self.loading = matches!(self.status.state, SourceState::Indexing);
                    self.selected_id = None;
                    self.active_subagent_id = None;
                    self.reload_threads(cx);
                }
                cx.emit(ModelChanged::ThemeChanged(theme));
                cx.notify();
            }
            RuntimeEvent::CompactAlert { .. } => {}
        }
    }

    pub fn set_active_source(&mut self, source: SourceKind, cx: &mut Context<Self>) {
        if self.active_source() == source {
            return;
        }
        if let Err(err) = self.state.set_active_source(source) {
            self.error = Some(err.message);
            cx.notify();
            return;
        }
        self.preferences.active_source = source;
        let snapshot = self.state.snapshot_for(source);
        self.status = snapshot.status;
        self.loading = matches!(self.status.state, SourceState::Indexing);
        self.selected_id = None;
        self.active_subagent_id = None;
        self.error = None;
        self.reload_threads(cx);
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
        self.active_subagent_id = None;
        self.refresh_selected_breakdown(cx);
        cx.notify();
    }

    pub fn select_subagent(&mut self, subagent_id: Option<String>, cx: &mut Context<Self>) {
        self.active_subagent_id = subagent_id;
        self.refresh_selected_breakdown(cx);
        cx.notify();
    }

    pub fn refresh_selected_breakdown(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.active_detail_thread() else {
            self.selected_breakdown = None;
            self.breakdown_key = None;
            return;
        };
        let key = (thread.source, thread.id.clone(), thread.observed_at.clone());
        if self.breakdown_key.as_ref() == Some(&key) {
            return;
        }
        self.breakdown_key = Some(key.clone());
        self.selected_breakdown = None;
        let state = self.state.clone();
        cx.spawn(async move |this, cx| {
            let breakdown = cx
                .background_executor()
                .spawn(async move { state.load_thread_breakdown(&thread) })
                .await;
            let _ = this.update(cx, |model, cx| {
                if model.breakdown_key.as_ref() == Some(&key) {
                    model.selected_breakdown = breakdown;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn runtime_state(&self) -> AppState {
        self.state.clone()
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
        let source = self.active_source();
        let (next_source, next_id) = if self.is_pinned(source, &thread_id) {
            (None, None)
        } else {
            (Some(source), Some(thread_id))
        };
        if let Err(err) = self.state.set_pinned_thread(next_source, next_id) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn unpin(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.state.set_pinned_thread(None, None) {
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

    pub fn set_notifications_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Err(err) = self.state.set_notifications_enabled(enabled) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn set_compact_threshold(
        &mut self,
        source: SourceKind,
        threshold: f64,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.state.set_compact_threshold(source, threshold) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn set_source_enabled(
        &mut self,
        source: SourceKind,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.state.set_source_enabled(source, enabled) {
            self.error = Some(err.message);
            cx.notify();
        }
    }

    pub fn source_root(&self, source: SourceKind) -> Option<String> {
        self.state.snapshot_for(source).status.root
    }

    pub fn set_source_root(&mut self, source: SourceKind, path: PathBuf, cx: &mut Context<Self>) {
        let is_active = source == self.active_source();
        if is_active {
            self.loading = true;
            cx.notify();
        }
        match self.state.set_source_root(source, path) {
            Ok(status) => {
                if is_active {
                    self.status = status;
                    self.query.clear();
                    self.loading = false;
                    self.reload_threads(cx);
                } else {
                    cx.notify();
                }
            }
            Err(err) => {
                if is_active {
                    self.loading = false;
                }
                self.error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        let source = self.active_source();
        self.loading = true;
        cx.notify();
        let state = self.state.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = state.rescan_and_publish(source);
            })
            .detach();
    }
}
