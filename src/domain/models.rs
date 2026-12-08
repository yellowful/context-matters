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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompactRisk {
    #[default]
    Safe,
    Warning,
    Imminent,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextBreakdown {
    pub system_and_tools_tokens: u64,
    pub conversation_tokens: u64,
    pub tool_outputs_tokens: u64,
    pub total_tokens: u64,
    pub context_window: u64,
    pub compaction_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Markdown => "md",
            ExportFormat::Json => "json",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Markdown => "Markdown",
            ExportFormat::Json => "JSON",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConversationRole {
    User,
    Assistant,
    Tool,
    System,
}

impl ConversationRole {
    pub fn heading(self) -> &'static str {
        match self {
            ConversationRole::User => "User",
            ConversationRole::Assistant => "Assistant",
            ConversationRole::Tool => "Tool",
            ConversationRole::System => "System",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallEntry {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationMessage {
    pub role: ConversationRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCallEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationExport {
    pub exported_at: String,
    pub thread: ThreadSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<ContextBreakdown>,
    pub messages: Vec<ConversationMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: String,
    #[serde(default)]
    pub source: SourceKind,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub plan_model: Option<String>,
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
    #[serde(default)]
    pub avg_tokens_per_turn: Option<u64>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub subagent_role: Option<String>,
}

impl ThreadSummary {
    pub fn is_subagent(&self) -> bool {
        self.parent_id.is_some()
    }
    pub fn estimated_turns_to_threshold(&self, threshold_percent: f64) -> Option<u32> {
        let used = self.used_tokens?;
        let window = self.context_window?;
        if window == 0 {
            return None;
        }
        let target_tokens = ((window as f64) * (threshold_percent / 100.0)).round() as u64;
        if used >= target_tokens {
            return Some(0);
        }
        let avg = self.avg_tokens_per_turn?;
        if avg == 0 {
            return None;
        }
        let remaining_to_threshold = target_tokens.saturating_sub(used);
        let turns = remaining_to_threshold.div_ceil(avg);
        Some(turns.min(u32::MAX as u64) as u32)
    }

    pub fn compact_risk(&self, threshold_percent: f64) -> CompactRisk {
        const WARNING_THRESHOLD_PERCENT: f64 = 60.0;
        let Some(percent) = self.estimated_percent else {
            return CompactRisk::Safe;
        };
        if percent >= threshold_percent {
            return CompactRisk::Imminent;
        }
        if percent >= WARNING_THRESHOLD_PERCENT {
            if let Some(turns) = self.estimated_turns_to_threshold(threshold_percent) {
                if turns <= 2 {
                    return CompactRisk::Imminent;
                }
            }
            return CompactRisk::Warning;
        }
        CompactRisk::Safe
    }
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

fn default_enabled_sources() -> Vec<SourceKind> {
    SourceKind::ALL.to_vec()
}

fn default_notifications_enabled() -> bool {
    true
}

fn default_codex_compact_threshold() -> f64 {
    85.0
}

fn default_antigravity_compact_threshold() -> f64 {
    75.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(default)]
    pub active_source: SourceKind,
    #[serde(default = "default_enabled_sources")]
    pub enabled_sources: Vec<SourceKind>,
    #[serde(default, alias = "sourceRoot")]
    pub codex_root: Option<String>,
    #[serde(default)]
    pub antigravity_root: Option<String>,
    pub pinned_thread_id: Option<String>,
    #[serde(default)]
    pub pinned_source: Option<SourceKind>,
    pub theme: Theme,
    #[serde(default = "default_notifications_enabled")]
    pub notifications_enabled: bool,
    #[serde(default = "default_codex_compact_threshold")]
    pub codex_compact_threshold: f64,
    #[serde(default = "default_antigravity_compact_threshold")]
    pub antigravity_compact_threshold: f64,
}

impl Preferences {
    pub fn enabled_sources_ordered(&self) -> Vec<SourceKind> {
        let ordered: Vec<SourceKind> = SourceKind::ALL
            .into_iter()
            .filter(|source| self.enabled_sources.contains(source))
            .collect();
        if ordered.is_empty() {
            SourceKind::ALL.to_vec()
        } else {
            ordered
        }
    }

    pub fn is_source_enabled(&self, source: SourceKind) -> bool {
        self.enabled_sources_ordered().contains(&source)
    }

    pub fn set_source_enabled(&mut self, source: SourceKind, enabled: bool) -> bool {
        let mut ordered = self.enabled_sources_ordered();
        if enabled {
            if ordered.contains(&source) {
                return false;
            }
            ordered.push(source);
            self.enabled_sources = SourceKind::ALL
                .into_iter()
                .filter(|candidate| ordered.contains(candidate))
                .collect();
            true
        } else {
            if !ordered.contains(&source) || ordered.len() <= 1 {
                return false;
            }
            ordered.retain(|candidate| *candidate != source);
            self.enabled_sources = ordered;
            if self.active_source == source {
                if let Some(first) = self.enabled_sources.first().copied() {
                    self.active_source = first;
                }
            }
            true
        }
    }

    pub fn ensure_valid_active_source(&mut self) -> bool {
        let ordered = self.enabled_sources_ordered();
        if !ordered.contains(&self.active_source) {
            if let Some(first) = ordered.first().copied() {
                self.active_source = first;
                return true;
            }
        }
        false
    }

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

    pub fn compact_threshold_for(&self, source: SourceKind) -> f64 {
        match source {
            SourceKind::Codex => self.codex_compact_threshold,
            SourceKind::Antigravity => self.antigravity_compact_threshold,
        }
    }

    pub fn set_compact_threshold_for(&mut self, source: SourceKind, threshold: f64) {
        let clamped = threshold.clamp(50.0, 98.0);
        match source {
            SourceKind::Codex => self.codex_compact_threshold = clamped,
            SourceKind::Antigravity => self.antigravity_compact_threshold = clamped,
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            active_source: SourceKind::Codex,
            enabled_sources: default_enabled_sources(),
            codex_root: None,
            antigravity_root: None,
            pinned_thread_id: None,
            pinned_source: None,
            theme: Theme::System,
            notifications_enabled: default_notifications_enabled(),
            codex_compact_threshold: default_codex_compact_threshold(),
            antigravity_compact_threshold: default_antigravity_compact_threshold(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_thread(used: u64, window: u64, avg: Option<u64>) -> ThreadSummary {
        ThreadSummary {
            id: "t-1".to_owned(),
            source: SourceKind::Codex,
            model: None,
            plan_model: None,
            title: Some("Test".to_owned()),
            cwd: None,
            project: None,
            last_event_at: String::new(),
            quality: Quality::Available,
            used_tokens: Some(used),
            context_window: Some(window),
            estimated_percent: Some(used as f64 / window as f64 * 100.0),
            estimated_remaining: Some(window.saturating_sub(used)),
            observed_at: None,
            rollout_count: 1,
            avg_tokens_per_turn: avg,
            parent_id: None,
            subagent_role: None,
        }
    }

    #[test]
    fn compact_risk_and_turns_estimation() {
        let safe = sample_thread(59_000, 100_000, Some(5_000));
        assert_eq!(safe.compact_risk(85.0), CompactRisk::Safe);
        assert_eq!(safe.compact_risk(75.0), CompactRisk::Safe);
        assert_eq!(safe.estimated_turns_to_threshold(85.0), Some(6));

        let warning = sample_thread(60_000, 100_000, Some(4_000));
        assert_eq!(warning.compact_risk(85.0), CompactRisk::Warning);
        assert_eq!(warning.compact_risk(75.0), CompactRisk::Warning);
        assert_eq!(warning.estimated_turns_to_threshold(85.0), Some(7));

        let imminent_by_turns = sample_thread(75_000, 100_000, Some(6_000));
        assert_eq!(imminent_by_turns.compact_risk(85.0), CompactRisk::Imminent);
        assert_eq!(
            imminent_by_turns.estimated_turns_to_threshold(85.0),
            Some(2)
        );

        let imminent_by_pct = sample_thread(86_000, 100_000, None);
        assert_eq!(imminent_by_pct.compact_risk(85.0), CompactRisk::Imminent);
        assert_eq!(imminent_by_pct.estimated_turns_to_threshold(85.0), Some(0));
    }

    #[test]
    fn legacy_preferences_deserialize_with_defaults() {
        let legacy = r#"{"pinnedThreadId":null,"theme":"system"}"#;
        let prefs: Preferences = serde_json::from_str(legacy).expect("should deserialize");
        assert!(prefs.notifications_enabled);
        assert_eq!(prefs.codex_compact_threshold, 85.0);
        assert_eq!(prefs.antigravity_compact_threshold, 75.0);
        assert_eq!(prefs.enabled_sources_ordered(), SourceKind::ALL.to_vec());
    }

    #[test]
    fn toggle_enabled_sources_switches_active_and_keeps_at_least_one() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.active_source, SourceKind::Codex);

        assert!(prefs.set_source_enabled(SourceKind::Codex, false));
        assert_eq!(
            prefs.enabled_sources_ordered(),
            vec![SourceKind::Antigravity]
        );
        assert_eq!(prefs.active_source, SourceKind::Antigravity);

        assert!(!prefs.set_source_enabled(SourceKind::Antigravity, false));
        assert_eq!(
            prefs.enabled_sources_ordered(),
            vec![SourceKind::Antigravity]
        );

        assert!(prefs.set_source_enabled(SourceKind::Codex, true));
        assert_eq!(
            prefs.enabled_sources_ordered(),
            vec![SourceKind::Codex, SourceKind::Antigravity]
        );
    }
}
