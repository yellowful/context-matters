mod antigravity;
mod codex;

use crate::domain::{AppError, ContextBreakdown, ConversationMessage, SourceKind, ThreadSummary};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct ScanResult {
    pub threads: Vec<ThreadSummary>,
    pub scanned_files: usize,
    pub unreadable_files: usize,
}

pub fn scan_source(kind: SourceKind, root: &Path) -> Result<ScanResult, AppError> {
    match kind {
        SourceKind::Codex => codex::scan_source(root),
        SourceKind::Antigravity => antigravity::scan_source(root),
    }
}

pub fn analyze_thread_breakdown(
    kind: SourceKind,
    root: &Path,
    thread: &ThreadSummary,
) -> Option<ContextBreakdown> {
    match kind {
        SourceKind::Codex => codex::analyze_thread_breakdown(root, thread),
        SourceKind::Antigravity => antigravity::analyze_thread_breakdown(root, thread),
    }
}

pub fn load_thread_messages(
    kind: SourceKind,
    root: &Path,
    thread: &ThreadSummary,
) -> Result<Vec<ConversationMessage>, AppError> {
    match kind {
        SourceKind::Codex => codex::load_thread_messages(root, thread),
        SourceKind::Antigravity => antigravity::load_thread_messages(root, thread),
    }
}

pub(crate) fn estimate_text_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let mut ascii_bytes = 0_u64;
    let mut non_ascii_chars = 0_u64;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_bytes += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    let ascii_est = (ascii_bytes as f64) / 4.0;
    let non_ascii_est = (non_ascii_chars as f64) / 1.5;
    (ascii_est + non_ascii_est).ceil().max(1.0) as u64
}

pub(crate) fn estimate_json_value_tokens(value: &Value) -> u64 {
    match value {
        Value::Null => 0,
        Value::Bool(_) | Value::Number(_) => 1,
        Value::String(s) => estimate_text_tokens(s),
        Value::Array(items) => items.iter().map(estimate_json_value_tokens).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| estimate_text_tokens(k) + estimate_json_value_tokens(v))
            .sum(),
    }
}

pub(crate) fn normalize_breakdown(
    used_tokens: u64,
    context_window: u64,
    raw_conversation: u64,
    raw_tool_outputs: u64,
    compaction_count: u32,
) -> ContextBreakdown {
    let raw_dynamic = raw_conversation.saturating_add(raw_tool_outputs);
    let (system_and_tools_tokens, conversation_tokens, tool_outputs_tokens) =
        if raw_dynamic <= used_tokens {
            (
                used_tokens.saturating_sub(raw_dynamic),
                raw_conversation,
                raw_tool_outputs,
            )
        } else if raw_dynamic == 0 {
            (used_tokens, 0, 0)
        } else {
            let conv = ((raw_conversation as f64 / raw_dynamic as f64) * used_tokens as f64).round()
                as u64;
            let conv = conv.min(used_tokens);
            let tools = used_tokens.saturating_sub(conv);
            (0, conv, tools)
        };

    ContextBreakdown {
        system_and_tools_tokens,
        conversation_tokens,
        tool_outputs_tokens,
        total_tokens: used_tokens,
        context_window,
        compaction_count,
    }
}

pub fn watch_path(kind: SourceKind, root: &Path) -> PathBuf {
    match kind {
        SourceKind::Codex => root.join("sessions"),
        SourceKind::Antigravity => root.join("brain"),
    }
}

pub fn detect_default_root(kind: SourceKind) -> Option<PathBuf> {
    match kind {
        SourceKind::Codex => {
            let candidate = std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|home| home.join(".codex")));
            candidate.filter(|path| path.join("sessions").is_dir())
        }
        SourceKind::Antigravity => {
            let candidate = std::env::var_os("ANTIGRAVITY_HOME")
                .map(PathBuf::from)
                .or_else(|| dirs::home_dir().map(|home| home.join(".gemini").join("antigravity")));
            candidate.filter(|path| path.join("brain").is_dir())
        }
    }
}

pub(crate) fn is_compaction_drop(prev: u64, current: u64) -> bool {
    if current >= prev || prev == 0 {
        return false;
    }
    let drop = prev - current;
    drop >= 5_000 && drop.saturating_mul(4) >= prev
}

pub(crate) fn compute_avg_tokens_per_turn(used_series: &[u64]) -> Option<u64> {
    if used_series.len() < 2 {
        return None;
    }
    let start_idx = used_series
        .windows(2)
        .enumerate()
        .rev()
        .find_map(|(idx, pair)| is_compaction_drop(pair[0], pair[1]).then_some(idx + 1))
        .unwrap_or(0);
    let post_compact = &used_series[start_idx..];
    let deltas: Vec<u64> = post_compact
        .windows(2)
        .filter_map(|pair| pair[1].checked_sub(pair[0]).filter(|delta| *delta > 0))
        .collect();
    if deltas.is_empty() {
        return None;
    }
    let recent = if deltas.len() > 5 {
        &deltas[deltas.len() - 5..]
    } else {
        &deltas
    };
    let sum: u64 = recent.iter().copied().sum();
    Some(sum / recent.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::compute_avg_tokens_per_turn;

    #[test]
    fn computes_average_from_recent_positive_deltas() {
        let series = [10_000, 15_000, 25_000, 35_000];
        assert_eq!(compute_avg_tokens_per_turn(&series), Some(8_333));
    }

    #[test]
    fn resets_burn_rate_after_compaction_drop() {
        let series = [10_000, 90_000, 20_000, 25_000, 35_000];
        assert_eq!(compute_avg_tokens_per_turn(&series), Some(7_500));
    }

    #[test]
    fn returns_none_when_insufficient_samples() {
        assert_eq!(compute_avg_tokens_per_turn(&[]), None);
        assert_eq!(compute_avg_tokens_per_turn(&[10_000]), None);
        assert_eq!(compute_avg_tokens_per_turn(&[10_000, 10_000]), None);
    }

    #[test]
    fn estimates_ascii_and_cjk_tokens() {
        assert_eq!(super::estimate_text_tokens(""), 0);
        assert_eq!(super::estimate_text_tokens("hello world!"), 3);
        assert_eq!(super::estimate_text_tokens("你好世界測試"), 4);
    }

    #[test]
    fn normalizes_breakdown_to_used_tokens() {
        let within = super::normalize_breakdown(10_000, 100_000, 3_000, 2_000, 0);
        assert_eq!(within.system_and_tools_tokens, 5_000);
        assert_eq!(within.conversation_tokens, 3_000);
        assert_eq!(within.tool_outputs_tokens, 2_000);

        let overflow = super::normalize_breakdown(10_000, 100_000, 15_000, 5_000, 1);
        assert_eq!(overflow.system_and_tools_tokens, 0);
        assert_eq!(overflow.conversation_tokens, 7_500);
        assert_eq!(overflow.tool_outputs_tokens, 2_500);
        assert_eq!(overflow.compaction_count, 1);
    }
}
