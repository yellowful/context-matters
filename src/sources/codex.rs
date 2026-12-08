use crate::{
    domain::{
        AppError, ContextBreakdown, ConversationMessage, ConversationRole, Quality, SourceKind,
        ThreadSummary, ToolCallEntry,
    },
    sources::{
        compute_avg_tokens_per_turn, estimate_json_value_tokens, is_compaction_drop,
        normalize_breakdown, ScanResult,
    },
};
use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
struct UsageCandidate {
    timestamp: String,
    used: u64,
    window: u64,
    tie_break: String,
}

#[derive(Debug, Default)]
struct ThreadBuilder {
    id: String,
    cwd: Option<String>,
    last_event_at: String,
    rollout_paths: HashSet<PathBuf>,
    usage: Option<UsageCandidate>,
    usage_history: Vec<(String, String, u64)>,
    had_parse_error: bool,
}

pub fn scan_source(root: &Path) -> Result<ScanResult, AppError> {
    validate_source(root)?;
    let titles = read_titles(&root.join("session_index.jsonl"));
    let sessions = root.join("sessions");
    let mut scanned_files = 0;
    let mut unreadable_files = 0;
    let mut threads: HashMap<String, ThreadBuilder> = HashMap::new();

    for entry in WalkDir::new(&sessions)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() || !is_rollout(entry.path()) {
            continue;
        }
        scanned_files += 1;
        match scan_rollout(entry.path()) {
            Ok(Some(file)) if !file.is_subagent => {
                let builder = threads.entry(file.thread_id.clone()).or_default();
                builder.id = file.thread_id;
                if builder.cwd.is_none() {
                    builder.cwd = file.cwd;
                }
                builder.last_event_at = max_timestamp(&builder.last_event_at, &file.last_event_at);
                builder.rollout_paths.insert(entry.path().to_path_buf());
                builder.had_parse_error |= file.had_parse_error;
                builder.usage_history.extend(file.usage_history);
                if let Some(candidate) = file.usage {
                    if builder
                        .usage
                        .as_ref()
                        .map(|old| usage_order(&candidate, old).is_gt())
                        .unwrap_or(true)
                    {
                        builder.usage = Some(candidate);
                    }
                }
            }
            Ok(_) => {}
            Err(_) => unreadable_files += 1,
        }
    }

    let mut items: Vec<_> = threads
        .into_values()
        .map(|builder| {
            let title = titles.get(&builder.id).cloned();
            let project = builder
                .cwd
                .as_deref()
                .and_then(|cwd| Path::new(cwd).file_name())
                .map(|name| name.to_string_lossy().into_owned());
            let (used_tokens, context_window, estimated_percent, estimated_remaining, observed_at) =
                match builder.usage {
                    Some(usage) => (
                        Some(usage.used),
                        Some(usage.window),
                        Some(usage.used as f64 / usage.window as f64 * 100.0),
                        Some(usage.window.saturating_sub(usage.used)),
                        Some(usage.timestamp),
                    ),
                    None => (None, None, None, None, None),
                };
            let quality = if builder.had_parse_error {
                Quality::Partial
            } else if used_tokens.is_some() {
                Quality::Available
            } else {
                Quality::Unknown
            };
            let mut history = builder.usage_history;
            history.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
            let used_series: Vec<u64> = history.into_iter().map(|(_, _, used)| used).collect();
            let avg_tokens_per_turn = compute_avg_tokens_per_turn(&used_series);
            ThreadSummary {
                id: builder.id,
                source: SourceKind::Codex,
                model: None,
                plan_model: None,
                title,
                cwd: builder.cwd,
                project,
                last_event_at: builder.last_event_at,
                quality,
                used_tokens,
                context_window,
                estimated_percent,
                estimated_remaining,
                observed_at,
                rollout_count: builder.rollout_paths.len() as u32,
                avg_tokens_per_turn,
                parent_id: None,
                subagent_role: None,
            }
        })
        .collect();
    items.sort_by(|left, right| {
        right
            .last_event_at
            .cmp(&left.last_event_at)
            .then_with(|| left.id.cmp(&right.id))
    });

    Ok(ScanResult {
        threads: items,
        scanned_files,
        unreadable_files,
    })
}

fn validate_source(root: &Path) -> Result<(), AppError> {
    if !root.is_absolute() {
        return Err(AppError::new("invalid_source", "資料目錄必須是絕對路徑。"));
    }
    let canonical = fs::canonicalize(root)
        .map_err(|_| AppError::new("source_unreadable", "資料目錄不存在或無法讀取。"))?;
    if !canonical.join("sessions").is_dir() {
        return Err(AppError::new(
            "invalid_source",
            "找不到 sessions 目錄，請選擇 Codex 資料根目錄。",
        ));
    }
    fs::read_dir(canonical.join("sessions"))
        .map_err(|_| AppError::new("source_unreadable", "sessions 目錄無法讀取。"))?;
    Ok(())
}

fn is_rollout(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with("rollout-") && name.ends_with(".jsonl"))
        .unwrap_or(false)
}

fn read_titles(path: &Path) -> HashMap<String, String> {
    let Ok(file) = File::open(path) else {
        return HashMap::new();
    };
    let mut titles = HashMap::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let (Some(id), Some(title)) = (
            value.get("id").and_then(Value::as_str),
            value.get("thread_name").and_then(Value::as_str),
        ) {
            titles.insert(id.to_owned(), title.to_owned());
        }
    }
    titles
}

struct RolloutScan {
    thread_id: String,
    cwd: Option<String>,
    is_subagent: bool,
    last_event_at: String,
    usage: Option<UsageCandidate>,
    usage_history: Vec<(String, String, u64)>,
    had_parse_error: bool,
}

fn scan_rollout(path: &Path) -> Result<Option<RolloutScan>, AppError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    let mut result: Option<RolloutScan> = None;
    let mut offset = 0_u64;

    loop {
        buffer.clear();
        let read = reader.read_until(b'\n', &mut buffer)?;
        if read == 0 {
            break;
        }
        let line_offset = offset;
        offset += read as u64;
        if !buffer.ends_with(b"\n") {
            break;
        }
        let value: Value = match serde_json::from_slice(&buffer) {
            Ok(value) => value,
            Err(_) => {
                if let Some(current) = &mut result {
                    current.had_parse_error = true;
                }
                continue;
            }
        };
        let timestamp = value
            .get("timestamp")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if value.get("type").and_then(Value::as_str) == Some("session_meta") {
            let payload = &value["payload"];
            let thread_id = payload
                .get("session_id")
                .and_then(Value::as_str)
                .or_else(|| payload.get("id").and_then(Value::as_str));
            let Some(thread_id) = thread_id else {
                continue;
            };
            let is_subagent = payload.get("parent_thread_id").is_some()
                || payload
                    .get("source")
                    .and_then(Value::as_object)
                    .is_some_and(|source| source.contains_key("subagent"));
            result = Some(RolloutScan {
                thread_id: thread_id.to_owned(),
                cwd: payload
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                is_subagent,
                last_event_at: timestamp,
                usage: None,
                usage_history: Vec::new(),
                had_parse_error: false,
            });
            continue;
        }
        let Some(current) = &mut result else {
            continue;
        };
        current.last_event_at = max_timestamp(&current.last_event_at, &timestamp);
        if value.get("type").and_then(Value::as_str) != Some("event_msg")
            || value.pointer("/payload/type").and_then(Value::as_str) != Some("token_count")
        {
            continue;
        }
        let used = value
            .pointer("/payload/info/last_token_usage/total_tokens")
            .and_then(Value::as_u64);
        let window = value
            .pointer("/payload/info/model_context_window")
            .and_then(Value::as_u64)
            .filter(|window| *window > 0);
        if let (Some(used), Some(window)) = (used, window) {
            let tie_break = format!("{}:{line_offset:020}", path.display());
            current
                .usage_history
                .push((timestamp.clone(), tie_break.clone(), used));
            let candidate = UsageCandidate {
                timestamp,
                used,
                window,
                tie_break,
            };
            if current
                .usage
                .as_ref()
                .map(|old| usage_order(&candidate, old).is_gt())
                .unwrap_or(true)
            {
                current.usage = Some(candidate);
            }
        }
    }
    Ok(result)
}

fn max_timestamp(left: &str, right: &str) -> String {
    if right > left {
        right.to_owned()
    } else {
        left.to_owned()
    }
}

fn usage_order(left: &UsageCandidate, right: &UsageCandidate) -> Ordering {
    left.timestamp
        .cmp(&right.timestamp)
        .then_with(|| left.tie_break.cmp(&right.tie_break))
}

fn find_matching_rollouts(root: &Path, thread_id: &str) -> Vec<PathBuf> {
    let sessions = root.join("sessions");
    if !sessions.is_dir() {
        return Vec::new();
    }

    let mut matching_files = Vec::new();
    for entry in WalkDir::new(&sessions)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() || !is_rollout(entry.path()) {
            continue;
        }
        if rollout_matches_thread(entry.path(), thread_id) {
            matching_files.push(entry.path().to_path_buf());
        }
    }
    matching_files.sort();
    matching_files
}

fn extract_text_from_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_owned(),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_owned());
                    }
                } else if let Some(s) = item.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_owned());
                    }
                }
            }
            parts.join("\n\n")
        }
        Value::Object(map) => {
            if let Some(text) = map.get("text").and_then(Value::as_str) {
                text.trim().to_owned()
            } else {
                serde_json::to_string_pretty(value).unwrap_or_default()
            }
        }
        other => other.to_string(),
    }
}

pub fn load_thread_messages(
    root: &Path,
    thread: &ThreadSummary,
) -> Result<Vec<ConversationMessage>, AppError> {
    let matching_files = find_matching_rollouts(root, &thread.id);
    if matching_files.is_empty() {
        return Ok(Vec::new());
    }

    let mut messages: Vec<ConversationMessage> = Vec::new();
    let mut pending_reasoning: Option<String> = None;

    for path in matching_files {
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            let Ok(read) = reader.read_until(b'\n', &mut buffer) else {
                break;
            };
            if read == 0 || !buffer.ends_with(b"\n") {
                break;
            }
            let Ok(value) = serde_json::from_slice::<Value>(&buffer) else {
                continue;
            };
            if value.get("type").and_then(Value::as_str) != Some("response_item") {
                continue;
            }
            let timestamp = value
                .get("timestamp")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let payload = &value["payload"];
            match payload.get("type").and_then(Value::as_str) {
                Some("message") => {
                    let role = match payload.get("role").and_then(Value::as_str) {
                        Some("user") => ConversationRole::User,
                        Some("assistant") => ConversationRole::Assistant,
                        Some("system") | Some("developer") => ConversationRole::System,
                        _ => continue,
                    };
                    let content = extract_text_from_value(&payload["content"]);
                    let reasoning = if role == ConversationRole::Assistant {
                        pending_reasoning.take()
                    } else {
                        None
                    };
                    if content.is_empty() && reasoning.is_none() {
                        continue;
                    }
                    messages.push(ConversationMessage {
                        role,
                        timestamp,
                        content,
                        reasoning,
                        tool_name: None,
                        tool_calls: Vec::new(),
                    });
                }
                Some("reasoning") => {
                    let summary = extract_text_from_value(&payload["summary"]);
                    if !summary.is_empty() {
                        match pending_reasoning.as_mut() {
                            Some(existing) => {
                                existing.push_str("\n\n");
                                existing.push_str(&summary);
                            }
                            None => pending_reasoning = Some(summary),
                        }
                    }
                }
                Some("function_call" | "custom_tool_call") => {
                    let name = payload
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_owned();
                    let arguments = payload
                        .get("arguments")
                        .or_else(|| payload.get("input"))
                        .map(|v| match v {
                            Value::String(s) => s.clone(),
                            other => serde_json::to_string_pretty(other).unwrap_or_default(),
                        })
                        .filter(|s| !s.trim().is_empty());
                    let entry = ToolCallEntry { name, arguments };
                    if let Some(last) = messages
                        .last_mut()
                        .filter(|m| m.role == ConversationRole::Assistant)
                    {
                        last.tool_calls.push(entry);
                    } else {
                        messages.push(ConversationMessage {
                            role: ConversationRole::Assistant,
                            timestamp,
                            content: String::new(),
                            reasoning: pending_reasoning.take(),
                            tool_name: None,
                            tool_calls: vec![entry],
                        });
                    }
                }
                Some("function_call_output" | "custom_tool_call_output") => {
                    let tool_name = payload
                        .get("name")
                        .or_else(|| payload.get("call_id"))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let content = extract_text_from_value(&payload["output"]);
                    if content.is_empty() {
                        continue;
                    }
                    messages.push(ConversationMessage {
                        role: ConversationRole::Tool,
                        timestamp,
                        content,
                        reasoning: None,
                        tool_name,
                        tool_calls: Vec::new(),
                    });
                }
                _ => {}
            }
        }
    }

    Ok(messages)
}

pub fn analyze_thread_breakdown(root: &Path, thread: &ThreadSummary) -> Option<ContextBreakdown> {
    let used_tokens = thread.used_tokens?;
    let context_window = thread.context_window.filter(|w| *w > 0)?;
    let matching_files = find_matching_rollouts(root, &thread.id);
    if matching_files.is_empty() {
        return None;
    }

    let mut raw_conversation = 0_u64;
    let mut raw_tool_outputs = 0_u64;
    let mut prev_total_tokens: Option<u64> = None;
    let mut compaction_count = 0_u32;

    for path in matching_files {
        let Ok(file) = File::open(&path) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            let Ok(read) = reader.read_until(b'\n', &mut buffer) else {
                break;
            };
            if read == 0 || !buffer.ends_with(b"\n") {
                break;
            }
            let Ok(value) = serde_json::from_slice::<Value>(&buffer) else {
                continue;
            };
            let entry_type = value.get("type").and_then(Value::as_str);
            if entry_type == Some("event_msg")
                && value.pointer("/payload/type").and_then(Value::as_str) == Some("token_count")
            {
                if let Some(total) = value
                    .pointer("/payload/info/last_token_usage/total_tokens")
                    .and_then(Value::as_u64)
                {
                    if let Some(prev) = prev_total_tokens {
                        if is_compaction_drop(prev, total) {
                            raw_conversation = 0;
                            raw_tool_outputs = 0;
                            compaction_count = compaction_count.saturating_add(1);
                        }
                    }
                    prev_total_tokens = Some(total);
                }
                continue;
            }
            if entry_type == Some("response_item") {
                let payload = &value["payload"];
                match payload.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        let role = payload.get("role").and_then(Value::as_str);
                        if matches!(role, Some("user") | Some("assistant")) {
                            raw_conversation = raw_conversation
                                .saturating_add(estimate_json_value_tokens(&payload["content"]));
                        }
                    }
                    Some("reasoning") => {
                        raw_conversation = raw_conversation
                            .saturating_add(estimate_json_value_tokens(&payload["summary"]));
                    }
                    Some(
                        "function_call"
                        | "function_call_output"
                        | "custom_tool_call"
                        | "custom_tool_call_output",
                    ) => {
                        raw_tool_outputs =
                            raw_tool_outputs.saturating_add(estimate_json_value_tokens(payload));
                    }
                    _ => {}
                }
            }
        }
    }

    Some(normalize_breakdown(
        used_tokens,
        context_window,
        raw_conversation,
        raw_tool_outputs,
        compaction_count,
    ))
}

fn rollout_matches_thread(path: &Path, target_thread_id: &str) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    for _ in 0..8 {
        buffer.clear();
        let Ok(read) = reader.read_until(b'\n', &mut buffer) else {
            return false;
        };
        if read == 0 {
            return false;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&buffer) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) == Some("session_meta") {
            let payload = &value["payload"];
            let thread_id = payload
                .get("session_id")
                .and_then(Value::as_str)
                .or_else(|| payload.get("id").and_then(Value::as_str));
            let is_subagent = payload.get("parent_thread_id").is_some()
                || payload
                    .get("source")
                    .and_then(Value::as_object)
                    .is_some_and(|source| source.contains_key("subagent"));
            return !is_subagent && thread_id == Some(target_thread_id);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_merges_rollouts_and_ignores_subagents() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/basic");
        let result = scan_source(&root).expect("fixture should scan");
        assert_eq!(result.threads.len(), 1);
        let thread = &result.threads[0];
        assert_eq!(thread.id, "01999999-1111-7777-8888-111111111111");
        assert_eq!(thread.rollout_count, 2);
        assert_eq!(thread.used_tokens, Some(80));
        assert_eq!(thread.context_window, Some(100));
        assert_eq!(thread.estimated_remaining, Some(20));
        assert_eq!(thread.estimated_percent, Some(80.0));
    }

    #[test]
    fn partial_final_line_is_not_committed() {
        let temp = tempfile::tempdir().expect("temp dir");
        let sessions = temp.path().join("sessions/2026/09/25");
        fs::create_dir_all(&sessions).expect("fixture directories");
        let complete = b"{\"timestamp\":\"2026-09-25T08:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"01999999-3333-7777-8888-333333333333\",\"cwd\":\"/example/partial\",\"source\":\"cli\"}}\n{\"timestamp\":\"2026-09-25T08:01:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"total_tokens\":10},\"model_context_window\":100}}}\n{\"timestamp\":\"2026-09-25T08:02:00Z\",\"type\":\"event_msg\"";
        fs::write(sessions.join("rollout-partial.jsonl"), complete).expect("fixture file");
        let result = scan_source(temp.path()).expect("fixture should scan");
        assert_eq!(result.threads[0].used_tokens, Some(10));
        assert_eq!(result.threads[0].quality, Quality::Available);
    }

    #[test]
    fn computes_breakdown_and_resets_after_compaction() {
        let temp = tempfile::tempdir().expect("temp dir");
        let sessions = temp.path().join("sessions/2026/09/25");
        fs::create_dir_all(&sessions).expect("fixture directories");
        let lines = concat!(
            "{\"timestamp\":\"2026-09-25T08:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"thread-1\",\"cwd\":\"/example\",\"source\":\"cli\"}}\n",
            "{\"timestamp\":\"2026-09-25T08:01:00Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"old long message before compact\"}}\n",
            "{\"timestamp\":\"2026-09-25T08:01:05Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"total_tokens\":8000},\"model_context_window\":10000}}}\n",
            "{\"timestamp\":\"2026-09-25T08:02:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"total_tokens\":2000},\"model_context_window\":10000}}}\n",
            "{\"timestamp\":\"2026-09-25T08:02:05Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"hello world!\"}}\n",
            "{\"timestamp\":\"2026-09-25T08:02:10Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"output\":\"0123456789abcdef0123456789abcdef\"}}\n"
        );
        fs::write(sessions.join("rollout-compact.jsonl"), lines).expect("fixture file");
        let result = scan_source(temp.path()).expect("fixture should scan");
        let breakdown = analyze_thread_breakdown(temp.path(), &result.threads[0])
            .expect("breakdown should exist");
        assert_eq!(breakdown.compaction_count, 1);
        assert_eq!(breakdown.total_tokens, 2000);
        assert_eq!(
            breakdown.system_and_tools_tokens
                + breakdown.conversation_tokens
                + breakdown.tool_outputs_tokens,
            2000
        );
        assert!(breakdown.conversation_tokens > 0);
        assert!(breakdown.tool_outputs_tokens > 0);
    }
}
