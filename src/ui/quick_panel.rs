use crate::ui::{
    model::{ModelChanged, MonitorModel},
    theme::apply_theme,
};
use context_matters::{
    domain::CompactRisk,
    format::{format_percent, format_time},
};
use gpui::{div, prelude::*, App, Context, Entity, Render, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    progress::Progress,
    v_flex, ActiveTheme, IconName, Sizable, StyledExt,
};
use std::sync::Arc;

pub struct QuickPanel {
    model: Entity<MonitorModel>,
    on_open_main: Arc<dyn Fn(&mut App) + Send + Sync>,
    _subscription: Subscription,
}

impl QuickPanel {
    pub fn new(
        model: Entity<MonitorModel>,
        on_open_main: Arc<dyn Fn(&mut App) + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.subscribe_in(&model, window, |_this, _model, event, window, cx| {
            if let ModelChanged::ThemeChanged(theme) = event {
                apply_theme(theme, Some(window), cx);
            }
            cx.notify();
        });

        let initial_theme = model.read(cx).preferences.theme.clone();
        apply_theme(&initial_theme, Some(window), cx);

        Self {
            model,
            on_open_main,
            _subscription: subscription,
        }
    }
}

impl Render for QuickPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let model = self.model.read(cx);
        let pinned_id = model.preferences.pinned_thread_id.clone();
        let thread = model.pinned_thread();
        let status_message = model.status.message.clone();
        let on_open_main = Arc::clone(&self.on_open_main);

        v_flex()
            .size_full()
            .justify_between()
            .p_4()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_lg()
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_start()
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.muted_foreground)
                                            .child(match thread.as_ref() {
                                                Some(t) => format!(
                                                    "Context Matters · {}",
                                                    t.source.display_name()
                                                ),
                                                None => "Context Matters".to_owned(),
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_bold()
                                            .text_color(theme.foreground)
                                            .truncate()
                                            .child(
                                                thread
                                                    .as_ref()
                                                    .and_then(|t| t.title.clone())
                                                    .unwrap_or_else(|| "尚未固定對話".to_owned()),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("quick-close")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(|_, window, _cx| {
                                        window.remove_window();
                                    }),
                            ),
                    )
                    .child(if let Some(ref t) = thread {
                        let percent_value =
                            t.estimated_percent.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
                        let project = t.project.clone().unwrap_or_else(|| "未知專案".to_owned());
                        let threshold = model.preferences.compact_threshold_for(t.source);
                        let risk = t.compact_risk(threshold);
                        let turns_left = t.estimated_turns_to_threshold(threshold);
                        let alert_hint = match risk {
                            CompactRisk::Imminent => Some((
                                theme.danger_foreground,
                                match turns_left {
                                    Some(0) | None => "⚠ 接近 Compact，建議換視窗".to_owned(),
                                    Some(n) => format!("⚠ 約剩 {n} 輪，建議換視窗"),
                                },
                            )),
                            CompactRisk::Warning => Some((
                                theme.warning_foreground,
                                match turns_left {
                                    Some(n) => format!("佔用偏高 · 約剩 {n} 輪"),
                                    None => "Context 佔用偏高".to_owned(),
                                },
                            )),
                            CompactRisk::Safe => None,
                        };
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_baseline()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_bold()
                                            .text_color(theme.foreground)
                                            .child(format_percent(t.estimated_percent)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Context 佔用估算"),
                                    ),
                            )
                            .child(Progress::new().value(percent_value))
                            .when_some(alert_hint, |this, (color, text)| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(color)
                                        .child(text),
                                )
                            })
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                format!("{} · {}", project, format_time(t.observed_at.as_deref())),
                            ))
                            .into_any_element()
                    } else {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(if pinned_id.is_some() {
                                "固定的對話目前無法讀取。"
                            } else {
                                "請從主視窗選擇並固定一個對話。"
                            })
                            .into_any_element()
                    })
                    .when_some(status_message, |this, msg| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.warning_foreground)
                                .child(msg),
                        )
                    }),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .when(thread.is_some(), |this| {
                        this.child(
                            Button::new("quick-unpin")
                                .small()
                                .label("取消固定")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.unpin(cx));
                                })),
                        )
                    })
                    .child(
                        Button::new("quick-open-main")
                            .primary()
                            .small()
                            .label("開啟主視窗")
                            .on_click(move |_, window, cx| {
                                window.remove_window();
                                on_open_main(cx);
                            }),
                    ),
            )
    }
}
