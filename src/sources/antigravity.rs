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
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone)]
struct UsageCandidate {
    timestamp: String,
    used: u64,
    window: Option<u64>,
    model: Option<String>,
    tie_break: u64,
}

#[derive(Debug, Clone, Default)]
struct ConversationSummaryMeta {
    title: Option<String>,
    cwd: Option<String>,
    parent_id: Option<String>,
}

pub fn scan_source(root: &Path) -> Result<ScanResult, AppError> {
    let canonical = validate_source(root)?;
    let brain_dir = canonical.join("brain");
    let db_meta = load_conversation_metadata(&canonical.join("conversation_summaries.db"));
    let mut scanned_files = 0;
    let mut unreadable_files = 0;
    let mut items = Vec::new();
    let mut subagent_roles: HashMap<String, String> = HashMap::new();

    let entries = fs::read_dir(&brain_dir)
        .map_err(|_| AppError::new("source_unreadable", "brain 目錄無法讀取。"))?;

    for entry in entries.filter_map(Result::ok) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let conversation_id = entry.file_name().to_string_lossy().into_owned();
        if conversation_id.starts_with('.') {
            continue;
        }
        let meta = db_meta.get(&conversation_id);
        let transcript_path = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        if !transcript_path.is_file() {
            continue;
        }
        scanned_files += 1;
        match scan_transcript(
            &conversation_id,
            &transcript_path,
            meta,
            &mut subagent_roles,
        ) {
            Ok(Some(summary)) => items.push(summary),
            Ok(None) => {}
            Err(_) => unreadable_files += 1,
        }
    }

    for item in &mut items {
        if item.is_subagent() {
            if let Some(role) = subagent_roles.get(&item.id) {
                item.subagent_role = Some(role.clone());
            } else if item.subagent_role.is_none() {
                item.subagent_role = item.title.clone();
            }
        }
    }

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

fn validate_source(root: &Path) -> Result<std::path::PathBuf, AppError> {
    if !root.is_absolute() {
        return Err(AppError::new("invalid_source", "資料目錄必須是絕對路徑。"));
    }
    let canonical = fs::canonicalize(root)
        .map_err(|_| AppError::new("source_unreadable", "資料目錄不存在或無法讀取。"))?;
    if !canonical.join("brain").is_dir() {
        return Err(AppError::new(
            "invalid_source",
            "找不到 brain 目錄，請選擇 Antigravity 資料根目錄。",
        ));
    }
    fs::read_dir(canonical.join("brain"))
        .map_err(|_| AppError::new("source_unreadable", "brain 目錄無法讀取。"))?;
    Ok(canonical)
}

fn load_conversation_metadata(db_path: &Path) -> HashMap<String, ConversationSummaryMeta> {
    if !db_path.is_file() {
        return HashMap::new();
    }
    let Ok(conn) = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return HashMap::new();
    };
    let _ = conn.busy_timeout(Duration::from_millis(200));
    let Ok(mut stmt) = conn.prepare(
        "SELECT conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth FROM conversation_summaries",
    ) else {
        return HashMap::new();
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
        ))
    }) else {
        return HashMap::new();
    };

    let mut metadata = HashMap::new();
    for (id, raw_title, raw_workspace_uris, raw_parent_id, _nesting_depth) in rows.flatten() {
        let title = {
            let trimmed = raw_title.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let cwd = parse_first_workspace_path(&raw_workspace_uris);
        let parent_id = {
            let trimmed = raw_parent_id.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        metadata.insert(
            id,
            ConversationSummaryMeta {
                title,
                cwd,
                parent_id,
            },
        );
    }
    metadata
}

fn parse_first_workspace_path(raw_workspace_uris: &str) -> Option<String> {
    let uris: Vec<String> = serde_json::from_str(raw_workspace_uris).ok()?;
    for uri in uris {
        let trimmed = uri.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path_str = if let Some(rest) = trimmed.strip_prefix("file://") {
            percent_decode(rest)
        } else {
            trimmed.to_owned()
        };
        let normalized = if path_str.len() > 1 {
            path_str.trim_end_matches('/').to_owned()
        } else {
            path_str
        };
        if !normalized.is_empty() {
            return Some(normalized);
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn scan_transcript(
    conversation_id: &str,
    path: &Path,
    meta: Option<&ConversationSummaryMeta>,
    subagent_roles: &mut HashMap<String, String>,
) -> Result<Option<ThreadSummary>, AppError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    let mut offset = 0_u64;
    let mut title: Option<String> = meta.and_then(|m| m.title.clone());
    let mut parent_id: Option<String> = meta.and_then(|m| m.parent_id.clone());
    let mut pending_subagent_roles: VecDeque<(Option<String>, String)> = VecDeque::new();
    let mut last_event_at = String::new();
    let mut plan_model: Option<String> = None;
    let mut usage: Option<UsageCandidate> = None;
    let mut usage_history: Vec<(String, u64, u64)> = Vec::new();
    let mut had_parse_error = false;
    let mut saw_any_line = false;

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
        saw_any_line = true;
        let value: Value = match serde_json::from_slice(&buffer) {
            Ok(value) => value,
            Err(_) => {
                had_parse_error = true;
                continue;
            }
        };

        let timestamp = value
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if timestamp > last_event_at {
            last_event_at = timestamp.clone();
        }

        let entry_type = value.get("type").and_then(Value::as_str);
        let step_index = value.get("step_index").and_then(Value::as_u64);

        if parent_id.is_none()
            && step_index == Some(0)
            && matches!(entry_type, Some("SYSTEM_MESSAGE") | Some("USER_INPUT"))
        {
            if let Some(content) = value.get("content").and_then(Value::as_str) {
                parent_id = extract_sender_parent_id(content);
            }
        }

        if title.is_none() && entry_type == Some("USER_INPUT") {
            if let Some(content) = value.get("content").and_then(Value::as_str) {
                title = extract_title_from_user_input(content);
            }
        }

        if entry_type == Some("PLANNER_RESPONSE") {
            if let Some(tool_calls) = value.get("tool_calls").and_then(Value::as_array) {
                for call in tool_calls {
                    let name = call
                        .get("name")
                        .or_else(|| call.pointer("/function/name"))
                        .and_then(Value::as_str);
                    if name == Some("exit_plan_mode") {
                        if let Some(m) = value
                            .get("model")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            plan_model = Some(m.to_owned());
                        }
                    }
                    if name == Some("invoke_subagent") {
                        let call_id = call
                            .get("id")
                            .or_else(|| call.get("call_id"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        if let Some(role) = extract_invoke_subagent_role(call) {
                            pending_subagent_roles.push_back((call_id, role));
                        }
                    }
                }
            }
            let input_tokens = value.get("input_tokens").and_then(Value::as_u64);
            let cache_read_tokens = value
                .get("cache_read_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output_tokens = value
                .get("output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let model = value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned);

            if let Some(input) = input_tokens {
                let used = input
                    .saturating_add(cache_read_tokens)
                    .saturating_add(output_tokens);
                usage_history.push((timestamp.clone(), line_offset, used));
                let window = model.as_deref().and_then(context_window_for_model);
                let candidate = UsageCandidate {
                    timestamp,
                    used,
                    window,
                    model,
                    tie_break: line_offset,
                };
                if usage
                    .as_ref()
                    .map(|old| usage_order(&candidate, old).is_gt())
                    .unwrap_or(true)
                {
                    usage = Some(candidate);
                }
            }
        } else if !pending_subagent_roles.is_empty() && entry_type != Some("USER_INPUT") {
            if let Some(conv_id) = extract_conversation_id_from_tool_result(&value) {
                let result_call_id = value
                    .get("tool_call_id")
                    .or_else(|| value.get("call_id"))
                    .and_then(Value::as_str);
                let matched_role = if let Some(cid) = result_call_id {
                    pending_subagent_roles
                        .iter()
                        .position(|(pending_id, _)| pending_id.as_deref() == Some(cid))
                        .and_then(|idx| pending_subagent_roles.remove(idx))
                        .map(|(_, role)| role)
                } else {
                    None
                }
                .or_else(|| pending_subagent_roles.pop_front().map(|(_, role)| role));
                if let Some(role) = matched_role {
                    subagent_roles.insert(conv_id, role);
                }
            }
        }
    }

    if !saw_any_line {
        return Ok(None);
    }

    let (model, used_tokens, context_window, estimated_percent, estimated_remaining, observed_at) =
        match usage {
            Some(candidate) => {
                let (percent, remaining) = match candidate.window {
                    Some(window) if window > 0 => (
                        Some(candidate.used as f64 / window as f64 * 100.0),
                        Some(window.saturating_sub(candidate.used)),
                    ),
                    _ => (None, None),
                };
                (
                    candidate.model,
                    Some(candidate.used),
                    candidate.window,
                    percent,
                    remaining,
                    (!candidate.timestamp.is_empty()).then_some(candidate.timestamp),
                )
            }
            None => (None, None, None, None, None, None),
        };

    let quality = if had_parse_error {
        Quality::Partial
    } else if used_tokens.is_some() && context_window.is_some() {
        Quality::Available
    } else {
        Quality::Unknown
    };

    usage_history.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    let used_series: Vec<u64> = usage_history.into_iter().map(|(_, _, used)| used).collect();
    let avg_tokens_per_turn = compute_avg_tokens_per_turn(&used_series);

    let workspace_cwd = meta.and_then(|m| m.cwd.clone());
    let project = workspace_cwd
        .as_deref()
        .and_then(|cwd| Path::new(cwd).file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let cwd = workspace_cwd.or_else(|| path.parent().map(|p| p.to_string_lossy().into_owned()));

    Ok(Some(ThreadSummary {
        id: conversation_id.to_owned(),
        source: SourceKind::Antigravity,
        model,
        plan_model,
        title,
        cwd,
        project,
        last_event_at,
        quality,
        used_tokens,
        context_window,
        estimated_percent,
        estimated_remaining,
        observed_at,
        rollout_count: 1,
        avg_tokens_per_turn,
        parent_id,
        subagent_role: None,
    }))
}

fn find_transcript_path(root: &Path, thread_id: &str) -> Option<PathBuf> {
    let logs_dir = root
        .join("brain")
        .join(thread_id)
        .join(".system_generated")
        .join("logs");
    let full_path = logs_dir.join("transcript_full.jsonl");
    if full_path.is_file() {
        return Some(full_path);
    }
    let compact_path = logs_dir.join("transcript.jsonl");
    if compact_path.is_file() {
        return Some(compact_path);
    }
    None
}

fn value_to_display_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_owned(),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                let text = value_to_display_text(item);
                if !text.is_empty() {
                    parts.push(text);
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

fn parse_antigravity_tool_calls(value: &Value) -> Vec<ToolCallEntry> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut calls = Vec::new();
    for item in items {
        let name = item
            .get("name")
            .or_else(|| item.pointer("/function/name"))
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_owned();
        let arguments = item
            .get("arguments")
            .or_else(|| item.get("args"))
            .or_else(|| item.pointer("/function/arguments"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => serde_json::to_string_pretty(other).unwrap_or_default(),
            })
            .filter(|s| !s.trim().is_empty());
        calls.push(ToolCallEntry { name, arguments });
    }
    calls
}

pub fn load_thread_messages(
    root: &Path,
    thread: &ThreadSummary,
) -> Result<Vec<ConversationMessage>, AppError> {
    let Some(path) = find_transcript_path(root, &thread.id) else {
        return Ok(Vec::new());
    };
    let file = File::open(&path)?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();

    let mut steps: Vec<(Option<u64>, ConversationMessage)> = Vec::new();

    loop {
        buffer.clear();
        let read = reader.read_until(b'\n', &mut buffer)?;
        if read == 0 || !buffer.ends_with(b"\n") {
            break;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&buffer) else {
            continue;
        };
        let step_index = value.get("step_index").and_then(Value::as_u64);
        if let Some(idx) = step_index {
            if steps
                .last()
                .and_then(|(s, _)| *s)
                .is_some_and(|last_idx| idx <= last_idx)
            {
                steps.retain(|(s, _)| s.is_none_or(|prev_idx| prev_idx < idx));
            }
        }

        let timestamp = value
            .get("timestamp")
            .or_else(|| value.get("created_at"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        let entry_type = value.get("type").and_then(Value::as_str);
        let message = match entry_type {
            Some("USER_INPUT") => {
                let content = value_to_display_text(&value["content"]);
                if content.is_empty() {
                    None
                } else {
                    Some(ConversationMessage {
                        role: ConversationRole::User,
                        timestamp,
                        content,
                        reasoning: None,
                        tool_name: None,
                        tool_calls: Vec::new(),
                    })
                }
            }
            Some("PLANNER_RESPONSE") => {
                let content = value
                    .get("response")
                    .or_else(|| value.get("content"))
                    .map(value_to_display_text)
                    .unwrap_or_default();
                let reasoning = value
                    .get("thinking")
                    .map(value_to_display_text)
                    .filter(|s| !s.is_empty());
                let tool_calls = value
                    .get("tool_calls")
                    .map(parse_antigravity_tool_calls)
                    .unwrap_or_default();
                if content.is_empty() && reasoning.is_none() && tool_calls.is_empty() {
                    None
                } else {
                    Some(ConversationMessage {
                        role: ConversationRole::Assistant,
                        timestamp,
                        content,
                        reasoning,
                        tool_name: None,
                        tool_calls,
                    })
                }
            }
            Some(other) if other.contains("TOOL") || other.contains("COMMAND") => {
                let tool_name = value
                    .get("tool_name")
                    .or_else(|| value.get("name"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .or_else(|| Some(other.to_owned()));
                let content = value
                    .get("output")
                    .or_else(|| value.get("result"))
                    .or_else(|| value.get("content"))
                    .map(value_to_display_text)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| serde_json::to_string_pretty(&value).unwrap_or_default());
                Some(ConversationMessage {
                    role: ConversationRole::Tool,
                    timestamp,
                    content,
                    reasoning: None,
                    tool_name,
                    tool_calls: Vec::new(),
                })
            }
            _ => None,
        };

        if let Some(msg) = message {
            steps.push((step_index, msg));
        }
    }

    Ok(steps.into_iter().map(|(_, msg)| msg).collect())
}

pub fn analyze_thread_breakdown(root: &Path, thread: &ThreadSummary) -> Option<ContextBreakdown> {
    let used_tokens = thread.used_tokens?;
    let context_window = thread.context_window.filter(|w| *w > 0)?;
    let path = find_transcript_path(root, &thread.id)?;

    let file = File::open(&path).ok()?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();

    struct StepContribution {
        step_index: Option<u64>,
        conv_tokens: u64,
        tool_tokens: u64,
        prompt_tokens: Option<u64>,
    }

    let mut steps: Vec<StepContribution> = Vec::new();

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
        let step_index = value.get("step_index").and_then(Value::as_u64);
        if let Some(idx) = step_index {
            if steps
                .last()
                .and_then(|s| s.step_index)
                .is_some_and(|last_idx| idx <= last_idx)
            {
                steps.retain(|s| s.step_index.is_none_or(|prev_idx| prev_idx < idx));
            }
        }

        let mut conv_tokens = 0_u64;
        let mut tool_tokens = 0_u64;
        let mut prompt_tokens = None;

        let entry_type = value.get("type").and_then(Value::as_str);
        match entry_type {
            Some("USER_INPUT") => {
                conv_tokens = estimate_json_value_tokens(&value["content"]);
            }
            Some("PLANNER_RESPONSE") => {
                if let Some(input) = value.get("input_tokens").and_then(Value::as_u64) {
                    let cache_read = value
                        .get("cache_read_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    prompt_tokens = Some(input.saturating_add(cache_read));
                }
                for key in ["response", "thinking", "content"] {
                    if let Some(field) = value.get(key) {
                        conv_tokens = conv_tokens.saturating_add(estimate_json_value_tokens(field));
                    }
                }
                if let Some(tool_calls) = value.get("tool_calls") {
                    tool_tokens =
                        tool_tokens.saturating_add(estimate_json_value_tokens(tool_calls));
                }
            }
            Some(other) if other.contains("TOOL") || other.contains("COMMAND") => {
                tool_tokens = estimate_json_value_tokens(&value);
            }
            _ => {}
        }

        steps.push(StepContribution {
            step_index,
            conv_tokens,
            tool_tokens,
            prompt_tokens,
        });
    }

    let mut raw_conversation = 0_u64;
    let mut raw_tool_outputs = 0_u64;
    let mut prev_prompt_tokens: Option<u64> = None;
    let mut compaction_count = 0_u32;

    for step in steps {
        if let Some(prompt) = step.prompt_tokens {
            if let Some(prev) = prev_prompt_tokens {
                if is_compaction_drop(prev, prompt) {
                    raw_conversation = 0;
                    raw_tool_outputs = 0;
                    compaction_count = compaction_count.saturating_add(1);
                }
            }
            prev_prompt_tokens = Some(prompt);
        }
        raw_conversation = raw_conversation.saturating_add(step.conv_tokens);
        raw_tool_outputs = raw_tool_outputs.saturating_add(step.tool_tokens);
    }

    Some(normalize_breakdown(
        used_tokens,
        context_window,
        raw_conversation,
        raw_tool_outputs,
        compaction_count,
    ))
}

pub fn context_window_for_model(model: &str) -> Option<u64> {
    let normalized = model.trim().to_ascii_lowercase();
    if normalized.starts_with("gemini-") {
        Some(1_000_000)
    } else if normalized.starts_with("claude-") {
        if normalized.contains("1m") {
            Some(1_000_000)
        } else {
            Some(200_000)
        }
    } else if normalized.starts_with("gpt-4.1") {
        Some(1_047_576)
    } else if normalized.starts_with("gpt-4o") {
        Some(128_000)
    } else if normalized.starts_with("gpt-5") {
        Some(400_000)
    } else if normalized.starts_with("o1")
        || normalized.starts_with("o3")
        || normalized.starts_with("o4")
    {
        Some(200_000)
    } else {
        None
    }
}

fn extract_title_from_user_input(content: &str) -> Option<String> {
    let body = if let Some(start) = content.find("<USER_REQUEST>") {
        let after = &content[start + "<USER_REQUEST>".len()..];
        if let Some(end) = after.find("</USER_REQUEST>") {
            &after[..end]
        } else {
            after
        }
    } else {
        content
    };

    let line = body.lines().map(str::trim).find(|line| !line.is_empty())?;

    let mut truncated: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        truncated.push('…');
    }
    Some(truncated)
}

fn extract_sender_parent_id(content: &str) -> Option<String> {
    let idx = content.find("sender=")?;
    let rest = &content[idx + "sender=".len()..];
    let token: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, ']' | '"' | '\'' | ',' | ')'))
        .collect();
    let trimmed = token.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn extract_invoke_subagent_role(call: &Value) -> Option<String> {
    let args = call
        .get("arguments")
        .or_else(|| call.get("args"))
        .or_else(|| call.pointer("/function/arguments"))?;
    let parsed: Value;
    let obj = match args {
        Value::Object(map) => map,
        Value::String(s) => {
            parsed = serde_json::from_str(s).ok()?;
            parsed.as_object()?
        }
        _ => return None,
    };
    obj.get("Role")
        .or_else(|| obj.get("role"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_conversation_id_from_value(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            if let Some(id) = map
                .get("conversationId")
                .or_else(|| map.get("conversation_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_owned());
            }
            for key in ["output", "result", "content", "data"] {
                if let Some(child) = map.get(key) {
                    if let Some(found) = extract_conversation_id_from_value(child) {
                        return Some(found);
                    }
                }
            }
            None
        }
        Value::String(s) => {
            if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                if let Some(found) = extract_conversation_id_from_value(&parsed) {
                    return Some(found);
                }
            }
            for marker in ["\"conversationId\":", "conversationId:", "conversationId="] {
                if let Some(idx) = s.find(marker) {
                    let rest = s[idx + marker.len()..].trim_start();
                    let rest = rest.strip_prefix('"').unwrap_or(rest);
                    let token: String = rest
                        .chars()
                        .take_while(|c| {
                            !c.is_whitespace() && !matches!(c, '"' | '\'' | ',' | '}' | ']' | ')')
                        })
                        .collect();
                    let trimmed = token.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(extract_conversation_id_from_value),
        _ => None,
    }
}

fn extract_conversation_id_from_tool_result(value: &Value) -> Option<String> {
    extract_conversation_id_from_value(value)
}

fn usage_order(left: &UsageCandidate, right: &UsageCandidate) -> Ordering {
    left.timestamp
        .cmp(&right.timestamp)
        .then_with(|| left.tie_break.cmp(&right.tie_break))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_antigravity_transcript_and_picks_latest_usage() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs = temp.path().join("brain/conv-1111/.system_generated/logs");
        fs::create_dir_all(&logs).expect("logs dir");
        let content = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-11-28T01:00:00Z\",\"content\":\"<USER_REQUEST>\\nHello Antigravity\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:00:05Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":10000,\"cache_read_tokens\":0,\"output_tokens\":200}\n",
            "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:01:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":5000,\"cache_read_tokens\":15000,\"output_tokens\":500}\n"
        );
        fs::write(logs.join("transcript.jsonl"), content).expect("transcript file");

        let result = scan_source(temp.path()).expect("should scan");
        assert_eq!(result.scanned_files, 1);
        assert_eq!(result.threads.len(), 1);
        let thread = &result.threads[0];
        assert_eq!(thread.id, "conv-1111");
        assert_eq!(thread.source, SourceKind::Antigravity);
        assert_eq!(thread.title.as_deref(), Some("Hello Antigravity"));
        assert_eq!(thread.model.as_deref(), Some("gemini-4-neon-low"));
        assert_eq!(thread.used_tokens, Some(20_500));
        assert_eq!(thread.context_window, Some(1_000_000));
        assert_eq!(thread.estimated_remaining, Some(979_500));
        assert_eq!(thread.quality, Quality::Available);
    }

    #[test]
    fn ignores_incomplete_trailing_line_and_marks_corrupt_as_partial() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs = temp.path().join("brain/conv-2222/.system_generated/logs");
        fs::create_dir_all(&logs).expect("logs dir");
        let content = concat!(
            "{not valid json}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:00:05Z\",\"model\":\"claude-sonnet-4\",\"input_tokens\":40000,\"cache_read_tokens\":10000,\"output_tokens\":0}\n",
            "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\""
        );
        fs::write(logs.join("transcript.jsonl"), content).expect("transcript file");

        let result = scan_source(temp.path()).expect("should scan");
        let thread = &result.threads[0];
        assert_eq!(thread.used_tokens, Some(50_000));
        assert_eq!(thread.context_window, Some(200_000));
        assert_eq!(thread.estimated_percent, Some(25.0));
        assert_eq!(thread.quality, Quality::Partial);
    }

    #[test]
    fn model_context_window_mapping_covers_known_families() {
        assert_eq!(
            context_window_for_model("gemini-4-neon-low"),
            Some(1_000_000)
        );
        assert_eq!(context_window_for_model("claude-sonnet-4"), Some(200_000));
        assert_eq!(
            context_window_for_model("claude-sonnet-4-1m"),
            Some(1_000_000)
        );
        assert_eq!(context_window_for_model("gpt-4o"), Some(128_000));
        assert_eq!(context_window_for_model("unknown-custom-model"), None);
    }

    #[test]
    fn ignores_minor_token_fluctuation_and_detects_real_compaction() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs = temp.path().join("brain/conv-3333/.system_generated/logs");
        fs::create_dir_all(&logs).expect("logs dir");
        let content = concat!(
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:00:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":5000,\"cache_read_tokens\":25000,\"output_tokens\":2000}\n",
            "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:01:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":2340,\"cache_read_tokens\":25656,\"output_tokens\":143}\n",
            "{\"step_index\":3,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:02:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":5000,\"cache_read_tokens\":75000,\"output_tokens\":500}\n",
            "{\"step_index\":4,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-11-28T01:03:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":5000,\"cache_read_tokens\":20000,\"output_tokens\":500}\n"
        );
        fs::write(logs.join("transcript.jsonl"), content).expect("transcript file");

        let result = scan_source(temp.path()).expect("should scan");
        let breakdown = analyze_thread_breakdown(temp.path(), &result.threads[0])
            .expect("breakdown should exist");
        assert_eq!(breakdown.compaction_count, 1);
    }

    #[test]
    fn loads_metadata_from_conversation_summaries_db_and_links_subagents() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs_a = temp.path().join("brain/conv-plan/.system_generated/logs");
        let logs_b = temp
            .path()
            .join("brain/conv-fallback/.system_generated/logs");
        let logs_sub = temp
            .path()
            .join("brain/conv-subagent/.system_generated/logs");
        fs::create_dir_all(&logs_a).expect("logs a");
        fs::create_dir_all(&logs_b).expect("logs b");
        fs::create_dir_all(&logs_sub).expect("logs sub");

        fs::write(
            logs_a.join("transcript.jsonl"),
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-11-28T01:00:00Z\",\"content\":\"<USER_REQUEST>\\n/plan\\n</USER_REQUEST>\"}\n",
        )
        .expect("transcript a");
        fs::write(
            logs_b.join("transcript.jsonl"),
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-11-28T01:01:00Z\",\"content\":\"<USER_REQUEST>\\nFallback title from prompt\\n</USER_REQUEST>\"}\n",
        )
        .expect("transcript b");
        fs::write(
            logs_sub.join("transcript.jsonl"),
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-11-28T01:02:00Z\",\"content\":\"<USER_REQUEST>\\nSubagent task\\n</USER_REQUEST>\"}\n",
        )
        .expect("transcript sub");

        let db_path = temp.path().join("conversation_summaries.db");
        let conn = Connection::open(&db_path).expect("open db");
        conn.execute(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                title TEXT NOT NULL DEFAULT '',
                workspace_uris TEXT NOT NULL DEFAULT '[]',
                parent_conversation_id TEXT NOT NULL DEFAULT '',
                nesting_depth INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )
        .expect("create table");
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth) VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                "conv-plan",
                "Software Release Planning and Versioning",
                "[\"file:///Users/ricardo/my%20projects/context-matters\"]",
                "",
                0,
            ),
        )
        .expect("insert row a");
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth) VALUES (?1, ?2, ?3, ?4, ?5)",
            ("conv-fallback", "", "[]", "", 0),
        )
        .expect("insert row b");
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, workspace_uris, parent_conversation_id, nesting_depth) VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                "conv-subagent",
                "Child task",
                "[\"file:///Users/ricardo/my%20projects/context-matters\"]",
                "conv-plan",
                1,
            ),
        )
        .expect("insert row sub");
        drop(conn);

        let result = scan_source(temp.path()).expect("should scan");
        assert_eq!(result.scanned_files, 3);
        assert_eq!(result.threads.len(), 3);

        let plan_thread = result
            .threads
            .iter()
            .find(|t| t.id == "conv-plan")
            .expect("conv-plan");
        assert_eq!(
            plan_thread.title.as_deref(),
            Some("Software Release Planning and Versioning")
        );
        assert_eq!(
            plan_thread.cwd.as_deref(),
            Some("/Users/ricardo/my projects/context-matters")
        );
        assert_eq!(plan_thread.project.as_deref(), Some("context-matters"));
        assert!(!plan_thread.is_subagent());

        let fallback_thread = result
            .threads
            .iter()
            .find(|t| t.id == "conv-fallback")
            .expect("conv-fallback");
        assert_eq!(
            fallback_thread.title.as_deref(),
            Some("Fallback title from prompt")
        );
        assert_eq!(fallback_thread.project, None);
        assert!(!fallback_thread.is_subagent());

        let subagent_thread = result
            .threads
            .iter()
            .find(|t| t.id == "conv-subagent")
            .expect("conv-subagent");
        assert!(subagent_thread.is_subagent());
        assert_eq!(subagent_thread.parent_id.as_deref(), Some("conv-plan"));
        assert_eq!(subagent_thread.subagent_role.as_deref(), Some("Child task"));
    }

    #[test]
    fn links_subagent_via_system_message_and_parent_invoke_subagent_role() {
        let temp = tempfile::tempdir().expect("temp dir");
        let parent_logs = temp.path().join("brain/parent-1/.system_generated/logs");
        let child_logs = temp.path().join("brain/child-1/.system_generated/logs");
        fs::create_dir_all(&parent_logs).expect("parent logs");
        fs::create_dir_all(&child_logs).expect("child logs");

        let parent_content = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-08T01:00:00Z\",\"content\":\"<USER_REQUEST>\\nImplement feature\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-08T01:00:05Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":10000,\"cache_read_tokens\":0,\"output_tokens\":200,\"tool_calls\":[{\"id\":\"call-1\",\"name\":\"invoke_subagent\",\"arguments\":\"{\\\"Role\\\":\\\"Codebase Researcher\\\",\\\"TypeName\\\":\\\"research\\\",\\\"Prompt\\\":\\\"check files\\\"}\"}]}\n",
            "{\"step_index\":2,\"type\":\"TOOL_RESULT\",\"created_at\":\"2026-12-08T01:00:06Z\",\"tool_call_id\":\"call-1\",\"output\":\"{\\\"conversationId\\\":\\\"child-1\\\"}\"}\n"
        );
        fs::write(parent_logs.join("transcript.jsonl"), parent_content).expect("parent transcript");

        let child_content = concat!(
            "{\"step_index\":0,\"type\":\"SYSTEM_MESSAGE\",\"created_at\":\"2026-12-08T01:00:06Z\",\"content\":\"[Message] timestamp=2026-12-08T01:00:06Z sender=parent-1 priority=HIGH content=check files\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-08T01:00:10Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":5000,\"cache_read_tokens\":1000,\"output_tokens\":100}\n"
        );
        fs::write(child_logs.join("transcript.jsonl"), child_content).expect("child transcript");

        let result = scan_source(temp.path()).expect("should scan");
        assert_eq!(result.threads.len(), 2);

        let child = result
            .threads
            .iter()
            .find(|t| t.id == "child-1")
            .expect("child-1");
        assert!(child.is_subagent());
        assert_eq!(child.parent_id.as_deref(), Some("parent-1"));
        assert_eq!(child.subagent_role.as_deref(), Some("Codebase Researcher"));
        assert_eq!(child.used_tokens, Some(6_100));
    }

    #[test]
    fn rewind_step_index_does_not_count_as_compaction() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs = temp.path().join("brain/conv-rewind/.system_generated/logs");
        fs::create_dir_all(&logs).expect("logs dir");
        let content = concat!(
            "{\"step_index\":16,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-01T08:14:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":2562,\"cache_read_tokens\":30622,\"output_tokens\":200}\n",
            "{\"step_index\":17,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-01T08:18:00Z\",\"content\":\"first attempt\"}\n",
            "{\"step_index\":24,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-01T08:19:00Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":15000,\"cache_read_tokens\":35829,\"output_tokens\":200}\n",
            "{\"step_index\":17,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-01T08:19:40Z\",\"content\":\"rewound attempt\"}\n",
            "{\"step_index\":18,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-01T08:19:45Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":3389,\"cache_read_tokens\":33185,\"output_tokens\":365}\n"
        );
        fs::write(logs.join("transcript.jsonl"), content).expect("transcript file");

        let result = scan_source(temp.path()).expect("should scan");
        let breakdown = analyze_thread_breakdown(temp.path(), &result.threads[0])
            .expect("breakdown should exist");
        assert_eq!(breakdown.compaction_count, 0);
    }

    #[test]
    fn detects_plan_execute_handoff_model() {
        let temp = tempfile::tempdir().expect("temp dir");
        let logs = temp
            .path()
            .join("brain/conv-plan-exec/.system_generated/logs");
        fs::create_dir_all(&logs).expect("logs dir");
        let content = concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-08T01:00:00Z\",\"content\":\"<USER_REQUEST>\\nPlan and execute\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-08T01:00:05Z\",\"model\":\"gemini-4-neon-low\",\"input_tokens\":10000,\"cache_read_tokens\":0,\"output_tokens\":200,\"tool_calls\":[{\"id\":\"call-1\",\"name\":\"exit_plan_mode\",\"arguments\":\"{}\"}]}\n",
            "{\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"created_at\":\"2026-12-08T01:01:00Z\",\"model\":\"gemini-4-hydrogen-low\",\"input_tokens\":12000,\"cache_read_tokens\":5000,\"output_tokens\":300}\n"
        );
        fs::write(logs.join("transcript.jsonl"), content).expect("transcript file");

        let result = scan_source(temp.path()).expect("should scan");
        assert_eq!(result.threads.len(), 1);
        let thread = &result.threads[0];
        assert_eq!(thread.plan_model.as_deref(), Some("gemini-4-neon-low"));
        assert_eq!(thread.model.as_deref(), Some("gemini-4-hydrogen-low"));
    }
}
