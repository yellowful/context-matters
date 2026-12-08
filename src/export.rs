use crate::{
    domain::{
        AppError, ContextBreakdown, ConversationExport, ConversationMessage, ConversationRole,
        ExportFormat, ThreadSummary,
    },
    format::{format_number, format_percent},
};
use chrono::Utc;
use std::fmt::Write;

pub fn build_export(
    thread: &ThreadSummary,
    breakdown: Option<ContextBreakdown>,
    messages: Vec<ConversationMessage>,
) -> ConversationExport {
    ConversationExport {
        exported_at: Utc::now().to_rfc3339(),
        thread: thread.clone(),
        breakdown,
        messages,
    }
}

pub fn render_json(export: &ConversationExport) -> Result<String, AppError> {
    serde_json::to_string_pretty(export)
        .map_err(|err| AppError::new("serialize_error", err.to_string()))
}

pub fn render_markdown(export: &ConversationExport, include_tools: bool) -> String {
    let thread = &export.thread;
    let title = thread
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("未命名對話");

    let mut out = String::new();
    let _ = writeln!(out, "# {title}\n");
    let _ = writeln!(out, "- **來源**：{}", thread.source.display_name());
    if let Some(model) = thread.model.as_deref() {
        let _ = writeln!(out, "- **模型**：{model}");
    }
    if let Some(cwd) = thread.cwd.as_deref() {
        let _ = writeln!(out, "- **專案路徑**：`{cwd}`");
    }
    let _ = writeln!(out, "- **Thread ID**：`{}`", thread.id);
    if thread.used_tokens.is_some() || thread.context_window.is_some() {
        let _ = writeln!(
            out,
            "- **Context 佔用**：{} / {} tokens ({})",
            format_number(thread.used_tokens),
            format_number(thread.context_window),
            format_percent(thread.estimated_percent),
        );
    }
    if let Some(breakdown) = &export.breakdown {
        if breakdown.compaction_count > 0 {
            let _ = writeln!(out, "- **Compaction 次數**：{}", breakdown.compaction_count);
        }
    }
    let _ = writeln!(out, "- **匯出時間**：{}", export.exported_at);
    let _ = writeln!(out, "\n---\n");

    let mut rendered_count = 0_usize;
    for msg in &export.messages {
        if msg.role == ConversationRole::Tool {
            if !include_tools {
                continue;
            }
            let name = msg.tool_name.as_deref().unwrap_or("tool");
            let _ = writeln!(out, "<details>");
            let _ = writeln!(out, "<summary>Tool Output: {name}</summary>\n");
            let _ = writeln!(out, "```text");
            let _ = writeln!(out, "{}", msg.content.trim());
            let _ = writeln!(out, "```\n");
            let _ = writeln!(out, "</details>\n");
            rendered_count += 1;
            continue;
        }

        let has_tools = include_tools && !msg.tool_calls.is_empty();
        if msg.content.trim().is_empty() && msg.reasoning.is_none() && !has_tools {
            continue;
        }

        match msg.timestamp.as_deref() {
            Some(ts) if !ts.is_empty() => {
                let _ = writeln!(out, "## {} ({ts})\n", msg.role.heading());
            }
            _ => {
                let _ = writeln!(out, "## {}\n", msg.role.heading());
            }
        }

        if let Some(reasoning) = msg.reasoning.as_deref().filter(|r| !r.trim().is_empty()) {
            let _ = writeln!(out, "<details>");
            let _ = writeln!(out, "<summary>Thinking</summary>\n");
            let _ = writeln!(out, "{}\n", reasoning.trim());
            let _ = writeln!(out, "</details>\n");
        }

        if !msg.content.trim().is_empty() {
            let _ = writeln!(out, "{}\n", msg.content.trim());
        }

        if has_tools {
            for call in &msg.tool_calls {
                let _ = writeln!(out, "<details>");
                let _ = writeln!(out, "<summary>Tool Call: {}</summary>\n", call.name);
                if let Some(args) = call.arguments.as_deref().filter(|a| !a.trim().is_empty()) {
                    let _ = writeln!(out, "```json");
                    let _ = writeln!(out, "{}", args.trim());
                    let _ = writeln!(out, "```\n");
                }
                let _ = writeln!(out, "</details>\n");
            }
        }

        rendered_count += 1;
    }

    if rendered_count == 0 {
        let _ = writeln!(out, "_（此對話沒有可匯出的訊息內容）_");
    }

    out
}

pub fn suggested_filename(thread: &ThreadSummary, format: ExportFormat) -> String {
    let date_prefix = thread
        .last_event_at
        .get(..10)
        .filter(|s| s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-')
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());

    let raw_name = thread
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(thread.id.as_str());

    let slug = sanitize_filename_segment(raw_name, 48);
    let base = if slug.is_empty() {
        "conversation".to_owned()
    } else {
        slug
    };

    format!("{date_prefix}-{base}.{}", format.extension())
}

fn sanitize_filename_segment(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut last_was_sep = false;
    let mut count = 0_usize;

    for ch in input.chars() {
        if count >= max_chars {
            break;
        }
        let invalid = matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\n' | '\r' | '\t'
        ) || ch.is_control();
        if invalid || ch.is_whitespace() {
            if !last_was_sep && !out.is_empty() {
                out.push('-');
                last_was_sep = true;
                count += 1;
            }
        } else {
            out.push(ch);
            last_was_sep = false;
            count += 1;
        }
    }

    out.trim_matches(['-', '.']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Quality, SourceKind, ToolCallEntry};

    fn sample_thread(title: Option<&str>) -> ThreadSummary {
        ThreadSummary {
            id: "thread-123456".to_owned(),
            source: SourceKind::Codex,
            model: Some("gpt-5.4".to_owned()),
            plan_model: None,
            title: title.map(ToOwned::to_owned),
            cwd: Some("/Users/dev/project".to_owned()),
            project: Some("project".to_owned()),
            last_event_at: "2026-12-01T10:00:00Z".to_owned(),
            quality: Quality::Available,
            used_tokens: Some(42_000),
            context_window: Some(200_000),
            estimated_percent: Some(21.0),
            estimated_remaining: Some(158_000),
            observed_at: Some("2026-12-01T10:00:00Z".to_owned()),
            rollout_count: 1,
            avg_tokens_per_turn: Some(4_000),
            parent_id: None,
            subagent_role: None,
        }
    }

    fn sample_messages() -> Vec<ConversationMessage> {
        vec![
            ConversationMessage {
                role: ConversationRole::User,
                timestamp: Some("2026-12-01T10:00:00Z".to_owned()),
                content: "幫我看一下 Cargo.toml".to_owned(),
                reasoning: None,
                tool_name: None,
                tool_calls: Vec::new(),
            },
            ConversationMessage {
                role: ConversationRole::Assistant,
                timestamp: Some("2026-12-01T10:00:05Z".to_owned()),
                content: "好的，我先讀取 Cargo.toml。".to_owned(),
                reasoning: Some("先檢查依賴項目".to_owned()),
                tool_name: None,
                tool_calls: vec![ToolCallEntry {
                    name: "read_file".to_owned(),
                    arguments: Some(r#"{"path":"Cargo.toml"}"#.to_owned()),
                }],
            },
            ConversationMessage {
                role: ConversationRole::Tool,
                timestamp: Some("2026-12-01T10:00:06Z".to_owned()),
                content: "[package]\nname = \"context-matters\"".to_owned(),
                reasoning: None,
                tool_name: Some("read_file".to_owned()),
                tool_calls: Vec::new(),
            },
        ]
    }

    #[test]
    fn suggested_filename_sanitizes_title_and_fallback() {
        let titled = sample_thread(Some("匯出: Markdown / JSON 測試?"));
        assert_eq!(
            suggested_filename(&titled, ExportFormat::Markdown),
            "2026-12-01-匯出-Markdown-JSON-測試.md"
        );

        let untitled = sample_thread(None);
        assert_eq!(
            suggested_filename(&untitled, ExportFormat::Json),
            "2026-12-01-thread-123456.json"
        );
    }

    #[test]
    fn render_markdown_respects_include_tools_toggle() {
        let export = build_export(&sample_thread(Some("測試對話")), None, sample_messages());

        let clean = render_markdown(&export, false);
        assert!(clean.contains("# 測試對話"));
        assert!(clean.contains("## User"));
        assert!(clean.contains("幫我看一下 Cargo.toml"));
        assert!(clean.contains("<summary>Thinking</summary>"));
        assert!(!clean.contains("Tool Call: read_file"));
        assert!(!clean.contains("Tool Output: read_file"));

        let with_tools = render_markdown(&export, true);
        assert!(with_tools.contains("<summary>Tool Call: read_file</summary>"));
        assert!(with_tools.contains("<summary>Tool Output: read_file</summary>"));
        assert!(with_tools.contains("[package]"));
    }

    #[test]
    fn render_json_round_trips_export_structure() {
        let export = build_export(&sample_thread(Some("JSON 測試")), None, sample_messages());
        let json = render_json(&export).expect("json should serialize");
        let parsed: ConversationExport =
            serde_json::from_str(&json).expect("json should deserialize");
        assert_eq!(parsed.thread.id, "thread-123456");
        assert_eq!(parsed.messages.len(), 3);
        assert_eq!(parsed.messages[1].tool_calls.len(), 1);
    }
}
