use context_matters::{
    domain::{CompactRisk, ContextBreakdown, ExportFormat, Quality, SourceKind, ThreadSummary},
    format::{format_compact_tokens, format_number, format_percent, format_time},
};
use gpui::{div, prelude::*, px, relative, rgb, App, SharedString, Styled, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    h_flex,
    progress::Progress,
    v_flex, ActiveTheme, Sizable, StyledExt,
};

use std::rc::Rc;

fn quality_label(quality: &Quality) -> &'static str {
    match quality {
        Quality::Available => "available",
        Quality::Unknown => "unknown",
        Quality::Partial => "partial",
        Quality::Unreadable => "unreadable",
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_thread_detail(
    thread: &ThreadSummary,
    breakdown: Option<&ContextBreakdown>,
    pinned: bool,
    copied: bool,
    include_tools: bool,
    export_status: Option<&(String, bool)>,
    compact_threshold: f64,
    parent_title: Option<&str>,
    subagents: &[ThreadSummary],
    subagents_collapsed: bool,
    on_back_to_parent: impl Fn(&mut Window, &mut App) + 'static,
    on_toggle_subagents: impl Fn(&mut Window, &mut App) + 'static,
    on_select_subagent: impl Fn(String, &mut Window, &mut App) + 'static,
    on_toggle_pin: impl Fn(&mut Window, &mut App) + 'static,
    on_copy_id: impl Fn(&mut Window, &mut App) + 'static,
    on_toggle_include_tools: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_export_md: impl Fn(&mut Window, &mut App) + 'static,
    on_export_json: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let percent_value = thread.estimated_percent.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
    let over_window = thread.estimated_percent.is_some_and(|p| p > 100.0);
    let risk = thread.compact_risk(compact_threshold);
    let turns_left = thread.estimated_turns_to_threshold(compact_threshold);
    let burn_rate_text = match (thread.avg_tokens_per_turn, turns_left) {
        (Some(avg), Some(0)) => format!("每輪約 +{} tokens · 已達警戒線", format_number(Some(avg))),
        (Some(avg), Some(turns)) => format!(
            "每輪約 +{} tokens · 約剩 {turns} 輪達 {:.0}%",
            format_number(Some(avg)),
            compact_threshold
        ),
        (Some(avg), None) => format!("每輪約 +{} tokens", format_number(Some(avg))),
        (None, _) => "尚無足夠輪次估算消耗速率".to_owned(),
    };
    let title = if parent_title.is_some() {
        thread
            .subagent_role
            .clone()
            .or_else(|| thread.title.clone())
            .unwrap_or_else(|| "Subagent".to_owned())
    } else {
        thread
            .title
            .clone()
            .unwrap_or_else(|| "未命名對話".to_owned())
    };
    let subagent_label = thread
        .subagent_role
        .clone()
        .or_else(|| thread.title.clone())
        .unwrap_or_else(|| "Subagent".to_owned());
    let cwd = thread.cwd.clone().unwrap_or_else(|| "路徑未知".to_owned());
    let on_select_subagent = Rc::new(on_select_subagent);

    let pin_button = if pinned {
        Button::new("toggle-pin")
            .label("取消固定")
            .on_click(move |_, window, cx| on_toggle_pin(window, cx))
    } else {
        Button::new("toggle-pin")
            .primary()
            .label("固定追蹤")
            .on_click(move |_, window, cx| on_toggle_pin(window, cx))
    };

    v_flex()
        .w_full()
        .max_w(px(720.0))
        .gap_4()
        .p_6()
        .when_some(parent_title, |this, parent| {
            let breadcrumb_label = format!("← {parent} / {subagent_label}");
            this.child(
                div()
                    .id("subagent-breadcrumb")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(theme.secondary)
                    .hover(|s| s.bg(theme.accent))
                    .cursor_pointer()
                    .text_xs()
                    .font_medium()
                    .text_color(theme.foreground)
                    .truncate()
                    .on_click(move |_, window, cx| on_back_to_parent(window, cx))
                    .child(breadcrumb_label),
            )
        })
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(if pinned {
                    theme.primary
                } else {
                    theme.muted_foreground
                })
                .child(if parent_title.is_some() {
                    "Subagent 詳情"
                } else if pinned {
                    "固定追蹤中"
                } else {
                    "對話詳情"
                }),
        )
        .child(
            div()
                .text_2xl()
                .font_bold()
                .text_color(theme.foreground)
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(cwd),
        )
        .child(render_context_usage_card(
            thread,
            breakdown,
            percent_value,
            cx,
        ))
        .when(risk != CompactRisk::Safe, |this| {
            let (bg, fg, msg) = match risk {
                CompactRisk::Imminent => (
                    theme.danger,
                    theme.danger_foreground,
                    format!(
                        "⚠ 接近 Compact 門檻（{:.0}%），建議開啟新視窗繼續。",
                        compact_threshold
                    ),
                ),
                CompactRisk::Warning => (
                    theme.warning,
                    theme.warning_foreground,
                    format!(
                        "注意：Context 佔用偏高，接近警戒線（{:.0}%）。",
                        compact_threshold
                    ),
                ),
                CompactRisk::Safe => unreachable!(),
            };
            this.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(bg)
                    .text_xs()
                    .font_semibold()
                    .text_color(fg)
                    .child(msg),
            )
        })
        .child(
            h_flex()
                .gap_3()
                .mt_2()
                .child(stat_card(
                    "已使用",
                    format!("{} tokens", format_number(thread.used_tokens)),
                    cx,
                ))
                .child(stat_card(
                    "估計剩餘",
                    format!("{} tokens", format_number(thread.estimated_remaining)),
                    cx,
                ))
                .child(stat_card(
                    "最後回報",
                    format_time(thread.observed_at.as_deref()),
                    cx,
                )),
        )
        .child(
            v_flex()
                .gap_1()
                .mt_2()
                .p_4()
                .rounded_md()
                .bg(theme.secondary)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(format!("Thread ID：{}", thread.id))
                        .child(
                            Button::new("copy-thread-id")
                                .ghost()
                                .xsmall()
                                .label(if copied { "已複製" } else { "複製" })
                                .on_click(move |_, window, cx| on_copy_id(window, cx)),
                        ),
                )
                .child(match thread.source {
                    SourceKind::Codex => format!(
                        "來源：Codex · {} 份 rollout · 品質 {}",
                        thread.rollout_count,
                        quality_label(&thread.quality)
                    ),
                    SourceKind::Antigravity => {
                        let quality = quality_label(&thread.quality);
                        match (thread.plan_model.as_deref(), thread.model.as_deref()) {
                            (Some(plan), Some(exec)) if plan != exec => format!(
                                "來源：Antigravity · 模型 {plan} (Plan) → {exec} (Exec) · 品質 {quality}"
                            ),
                            _ => format!(
                                "來源：Antigravity · 模型 {} · 品質 {quality}",
                                thread.model.as_deref().unwrap_or("未知")
                            ),
                        }
                    }
                })
                .child(format!("消耗速率：{burn_rate_text}"))
                .when(over_window, |this| {
                    this.child(
                        div()
                            .text_color(theme.warning_foreground)
                            .child("注意：回報量超過模型窗口，數值保留原始比例，長條限制為 100%。"),
                    )
                }),
        )
        .child(
            v_flex()
                .gap_2()
                .mt_2()
                .child(
                    h_flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(pin_button.small())
                        .child(
                            Button::new("export-markdown")
                                .small()
                                .label(format!("匯出 {}", ExportFormat::Markdown.label()))
                                .on_click(move |_, window, cx| on_export_md(window, cx)),
                        )
                        .child(
                            Button::new("export-json")
                                .small()
                                .label(format!("匯出 {}", ExportFormat::Json.label()))
                                .on_click(move |_, window, cx| on_export_json(window, cx)),
                        )
                        .child(
                            div().ml_2().child(
                                Checkbox::new("export-include-tools")
                                    .checked(include_tools)
                                    .label("包含工具呼叫")
                                    .on_click(move |checked, window, cx| {
                                        on_toggle_include_tools(*checked, window, cx);
                                    }),
                            ),
                        ),
                )
                .when_some(export_status, |this, (msg, is_error)| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(if *is_error {
                                theme.danger_foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(msg.clone()),
                    )
                }),
        )
        .when(parent_title.is_none() && !subagents.is_empty(), |this| {
            this.child(render_subagents_card(
                subagents,
                subagents_collapsed,
                compact_threshold,
                on_toggle_subagents,
                on_select_subagent,
                cx,
            ))
        })
}

fn render_context_usage_card(
    thread: &ThreadSummary,
    breakdown: Option<&ContextBreakdown>,
    percent_value: f32,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let sys_color = rgb(0x9b87f5);
    let conv_color = rgb(0xf97316);
    let tool_color = rgb(0x38bdf8);

    let tokens_ratio = match (thread.used_tokens, thread.context_window) {
        (Some(used), Some(window)) => format!(
            "~{} / {} Tokens",
            format_compact_tokens(used),
            format_compact_tokens(window)
        ),
        (Some(used), None) => format!("~{} Tokens", format_compact_tokens(used)),
        _ => "尚無 token 回報".to_owned(),
    };

    let percent_subtitle = match breakdown {
        Some(b) if b.compaction_count > 0 => format!(
            "{} Full · 已壓縮 {} 次",
            format_percent(thread.estimated_percent),
            b.compaction_count
        ),
        _ => format!("{} Full", format_percent(thread.estimated_percent)),
    };

    v_flex()
        .gap_3()
        .mt_2()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(
            h_flex()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child("Context Usage"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tokens_ratio),
                ),
        )
        .child(
            div()
                .text_2xl()
                .font_bold()
                .text_color(theme.foreground)
                .child(percent_subtitle),
        )
        .child(match breakdown {
            Some(b) if b.context_window > 0 => {
                let denom = b.context_window.max(b.total_tokens) as f32;
                let sys_w = (b.system_and_tools_tokens as f32 / denom).clamp(0.0, 1.0);
                let conv_w = (b.conversation_tokens as f32 / denom).clamp(0.0, 1.0);
                let tool_w = (b.tool_outputs_tokens as f32 / denom).clamp(0.0, 1.0);
                h_flex()
                    .w_full()
                    .h(px(8.0))
                    .rounded_full()
                    .bg(theme.secondary)
                    .overflow_hidden()
                    .gap(px(1.5))
                    .when(b.system_and_tools_tokens > 0, |bar| {
                        bar.child(div().h_full().w(relative(sys_w)).bg(sys_color))
                    })
                    .when(b.conversation_tokens > 0, |bar| {
                        bar.child(div().h_full().w(relative(conv_w)).bg(conv_color))
                    })
                    .when(b.tool_outputs_tokens > 0, |bar| {
                        bar.child(div().h_full().w(relative(tool_w)).bg(tool_color))
                    })
                    .into_any_element()
            }
            _ => Progress::new().value(percent_value).into_any_element(),
        })
        .when_some(breakdown, |card, b| {
            card.child(
                v_flex()
                    .gap_2()
                    .pt_1()
                    .child(breakdown_row(
                        sys_color,
                        "System & Tools (est.)",
                        b.system_and_tools_tokens,
                        cx,
                    ))
                    .child(breakdown_row(
                        conv_color,
                        "Conversation (est.)",
                        b.conversation_tokens,
                        cx,
                    ))
                    .child(breakdown_row(
                        tool_color,
                        "Tool Outputs (est.)",
                        b.tool_outputs_tokens,
                        cx,
                    )),
            )
        })
}

fn breakdown_row(
    color: gpui::Rgba,
    label: &'static str,
    tokens: u64,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().size(px(10.0)).rounded(px(2.5)).bg(color))
                .child(div().text_color(theme.foreground).child(label)),
        )
        .child(
            div()
                .text_color(theme.muted_foreground)
                .child(format!("~{}", format_compact_tokens(tokens))),
        )
}

fn stat_card(label: &'static str, value: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    v_flex()
        .flex_1()
        .gap_1()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(theme.foreground)
                .child(value.into()),
        )
}

fn render_subagents_card(
    subagents: &[ThreadSummary],
    collapsed: bool,
    compact_threshold: f64,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    on_select: Rc<impl Fn(String, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let chevron_glyph = if collapsed { "▶" } else { "▼" };
    let header_label = format!("Subagents ({})", subagents.len());

    v_flex()
        .gap_2()
        .mt_2()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .child(
            h_flex()
                .id("subagents-card-header")
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_click(move |_, window, cx| on_toggle(window, cx))
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .w(px(16.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .text_color(theme.foreground)
                                .child(chevron_glyph),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(header_label),
                        ),
                ),
        )
        .when(!collapsed, |card| {
            card.child(v_flex().gap_1().children(subagents.iter().map(|sub| {
                let sub_id = sub.id.clone();
                let on_select = Rc::clone(&on_select);
                let label = sub
                    .subagent_role
                    .clone()
                    .or_else(|| sub.title.clone())
                    .unwrap_or_else(|| "Subagent".to_owned());
                let percent = sub.estimated_percent.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
                let risk = sub.compact_risk(compact_threshold);
                let bar_color = match risk {
                    CompactRisk::Imminent => theme.danger_foreground,
                    CompactRisk::Warning => theme.warning_foreground,
                    CompactRisk::Safe => theme.primary,
                };
                let pct_color = match risk {
                    CompactRisk::Imminent => theme.danger_foreground,
                    CompactRisk::Warning => theme.warning_foreground,
                    CompactRisk::Safe => theme.muted_foreground,
                };
                let tokens_text = sub
                    .used_tokens
                    .map(|u| format!("~{}", format_compact_tokens(u)))
                    .unwrap_or_else(|| "--".to_owned());
                let pct_text = format_percent(sub.estimated_percent);

                h_flex()
                    .id(SharedString::from(format!("subagent-row-{}", sub.id)))
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.accent))
                    .on_click(move |_, window, cx| on_select(sub_id.clone(), window, cx))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_medium()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(label),
                    )
                    .child(
                        div()
                            .w(px(72.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(theme.secondary)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative((percent / 100.0).clamp(0.0, 1.0)))
                                    .bg(bar_color),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tokens_text),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(pct_color)
                            .when(risk == CompactRisk::Imminent, |d| d.font_semibold())
                            .child(pct_text),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("›"),
                    )
            })))
        })
}
