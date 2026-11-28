use context_matters::{
    domain::{Quality, SourceKind, ThreadSummary},
    format::{format_number, format_percent, format_time},
};
use gpui::{div, prelude::*, px, App, SharedString, Styled, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    progress::Progress,
    v_flex, ActiveTheme, Sizable, StyledExt,
};

fn quality_label(quality: &Quality) -> &'static str {
    match quality {
        Quality::Available => "available",
        Quality::Unknown => "unknown",
        Quality::Partial => "partial",
        Quality::Unreadable => "unreadable",
    }
}

pub fn render_thread_detail(
    thread: &ThreadSummary,
    pinned: bool,
    on_toggle_pin: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let percent_value = thread.estimated_percent.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
    let over_window = thread.estimated_percent.is_some_and(|p| p > 100.0);
    let title = thread
        .title
        .clone()
        .unwrap_or_else(|| "未命名對話".to_owned());
    let cwd = thread.cwd.clone().unwrap_or_else(|| "路徑未知".to_owned());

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
        .size_full()
        .max_w(px(720.0))
        .gap_4()
        .p_6()
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(if pinned {
                    theme.primary
                } else {
                    theme.muted_foreground
                })
                .child(if pinned {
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
        .child(
            h_flex()
                .items_baseline()
                .justify_between()
                .mt_2()
                .child(
                    div()
                        .text_3xl()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(format_percent(thread.estimated_percent)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Context 佔用估算"),
                ),
        )
        .child(Progress::new().value(percent_value))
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
                .child(format!("Thread ID：{}", thread.id))
                .child(match thread.source {
                    SourceKind::Codex => format!(
                        "來源：Codex · {} 份 rollout · 品質 {}",
                        thread.rollout_count,
                        quality_label(&thread.quality)
                    ),
                    SourceKind::Antigravity => format!(
                        "來源：Antigravity · 模型 {} · 品質 {}",
                        thread.model.as_deref().unwrap_or("未知"),
                        quality_label(&thread.quality)
                    ),
                })
                .when(over_window, |this| {
                    this.child(
                        div()
                            .text_color(theme.warning_foreground)
                            .child("注意：回報量超過模型窗口，數值保留原始比例，長條限制為 100%。"),
                    )
                }),
        )
        .child(div().mt_2().child(pin_button.small()))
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
