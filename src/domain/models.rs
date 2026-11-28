use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    #[default]
    Codex,
    Antigravity,
}

impl SourceKind {
    pub const ALL: [SourceKind; 2] = [SourceKind::Codex, SourceKind::Antigravity];

    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Codex => "codex",
            SourceKind::Antigravity => "antigravity",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            SourceKind::Codex => "Codex",
            SourceKind::Antigravity => "Antigravity",
        }
    }

    pub fn default_root_hint(self) -> &'static str {
        match self {
            SourceKind::Codex => "~/.codex",
            SourceKind::Antigravity => "~/.gemini/antigravity",
        }
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Available,
    Unknown,
    Partial,
    Unreadable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: String,
    #[serde(default)]
    pub source: SourceKind,
    #[serde(default)]
    pub model: Option<String>,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub project: Option<String>,
    pub last_event_at: String,
    pub quality: Quality,
    pub used_tokens: Option<u64>,
    pub context_window: Option<u64>,
    pub estimated_percent: Option<f64>,
    pub estimated_remaining: Option<u64>,
    pub observed_at: Option<String>,
    pub rollout_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPage {
    pub items: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub root: Option<String>,
    pub state: SourceState,
    pub thread_count: usize,
    pub scanned_files: usize,
    pub unreadable_files: usize,
    pub last_scan_at: Option<String>,
    pub message: Option<String>,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceState {
    NotConfigured,
    Indexing,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(default)]
    pub active_source: SourceKind,
    #[serde(default, alias = "sourceRoot")]
    pub codex_root: Option<String>,
    #[serde(default)]
    pub antigravity_root: Option<String>,
    pub pinned_thread_id: Option<String>,
    #[serde(default)]
    pub pinned_source: Option<SourceKind>,
    pub theme: Theme,
}

impl Preferences {
    pub fn root_for(&self, source: SourceKind) -> Option<&str> {
        match source {
            SourceKind::Codex => self.codex_root.as_deref(),
            SourceKind::Antigravity => self.antigravity_root.as_deref(),
        }
    }

    pub fn set_root_for(&mut self, source: SourceKind, root: Option<String>) {
        match source {
            SourceKind::Codex => self.codex_root = root,
            SourceKind::Antigravity => self.antigravity_root = root,
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            active_source: SourceKind::Codex,
            codex_root: None,
            antigravity_root: None,
            pinned_thread_id: None,
            pinned_source: None,
            theme: Theme::System,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreferencesPatch {
    pub pinned_thread_id: Option<Option<String>>,
    pub theme: Option<Theme>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
}

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::new("io_error", error.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new("cache_error", error.to_string())
    }
}
