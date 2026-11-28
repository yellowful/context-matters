use crate::{
    domain::{AppError, ContextBreakdown, Quality, SourceKind, ThreadSummary},
    sources::{
        compute_avg_tokens_per_turn, estimate_json_value_tokens, is_compaction_drop,
        normalize_breakdown, ScanResult,
    },
};
use serde_json::Value;
use std::{
    cmp::Ordering,
    fs::{self, File},
    io::{BufRead, BufReader},
    path::Path,
};

#[derive(Debug, Clone)]
struct UsageCandidate {
    timestamp: String,
    used: u64,
    window: Option<u64>,
    model: Option<String>,
    tie_break: u64,
}

pub fn scan_source(root: &Path) -> Result<ScanResult, AppError> {
    let canonical = validate_source(root)?;
    let brain_dir = canonical.join("brain");
    let mut scanned_files = 0;
    let mut unreadable_files = 0;
    let mut items = Vec::new();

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
        let transcript_path = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        if !transcript_path.is_file() {
            continue;
        }
        scanned_files += 1;
        match scan_transcript(&conversation_id, &transcript_path) {
            Ok(Some(summary)) => items.push(summary),
            Ok(None) => {}
            Err(_) => unreadable_files += 1,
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

fn scan_transcript(conversation_id: &str, path: &Path) -> Result<Option<ThreadSummary>, AppError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    let mut offset = 0_u64;
    let mut title: Option<String> = None;
    let mut last_event_at = String::new();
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

        if title.is_none() && entry_type == Some("USER_INPUT") {
            if let Some(content) = value.get("content").and_then(Value::as_str) {
                title = extract_title_from_user_input(content);
            }
        }

        if entry_type == Some("PLANNER_RESPONSE") {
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

    Ok(Some(ThreadSummary {
        id: conversation_id.to_owned(),
        source: SourceKind::Antigravity,
        model,
        title,
        cwd: path.parent().map(|p| p.to_string_lossy().into_owned()),
        project: None,
        last_event_at,
        quality,
        used_tokens,
        context_window,
        estimated_percent,
        estimated_remaining,
        observed_at,
        rollout_count: 1,
        avg_tokens_per_turn,
    }))
}

pub fn analyze_thread_breakdown(root: &Path, thread: &ThreadSummary) -> Option<ContextBreakdown> {
    let used_tokens = thread.used_tokens?;
    let context_window = thread.context_window.filter(|w| *w > 0)?;
    let logs_dir = root
        .join("brain")
        .join(&thread.id)
        .join(".system_generated")
        .join("logs");
    let full_path = logs_dir.join("transcript_full.jsonl");
    let path = if full_path.is_file() {
        full_path
    } else {
        let compact_path = logs_dir.join("transcript.jsonl");
        if compact_path.is_file() {
            compact_path
        } else {
            return None;
        }
    };

    let file = File::open(&path).ok()?;
    let mut reader = BufReader::new(file);
    let mut buffer = Vec::new();
    let mut raw_conversation = 0_u64;
    let mut raw_tool_outputs = 0_u64;
    let mut prev_total_tokens: Option<u64> = None;
    let mut compaction_count = 0_u32;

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
        match entry_type {
            Some("USER_INPUT") => {
                raw_conversation =
                    raw_conversation.saturating_add(estimate_json_value_tokens(&value["content"]));
            }
            Some("PLANNER_RESPONSE") => {
                if let Some(input) = value.get("input_tokens").and_then(Value::as_u64) {
                    let cache_read = value
                        .get("cache_read_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let prompt_tokens = input.saturating_add(cache_read);
                    if let Some(prev) = prev_total_tokens {
                        if is_compaction_drop(prev, prompt_tokens) {
                            raw_conversation = 0;
                            raw_tool_outputs = 0;
                            compaction_count = compaction_count.saturating_add(1);
                        }
                    }
                    prev_total_tokens = Some(prompt_tokens);
                }
                for key in ["response", "thinking", "content"] {
                    if let Some(field) = value.get(key) {
                        raw_conversation =
                            raw_conversation.saturating_add(estimate_json_value_tokens(field));
                    }
                }
                if let Some(tool_calls) = value.get("tool_calls") {
                    raw_tool_outputs =
                        raw_tool_outputs.saturating_add(estimate_json_value_tokens(tool_calls));
                }
            }
            Some(other) if other.contains("TOOL") || other.contains("COMMAND") => {
                raw_tool_outputs =
                    raw_tool_outputs.saturating_add(estimate_json_value_tokens(&value));
            }
            _ => {}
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
}
