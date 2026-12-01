use crate::ui::{
    model::{ModelChanged, MonitorModel},
    theme::apply_theme,
    thread_detail::render_thread_detail,
};
use context_matters::{
    domain::{
        CompactRisk, ExportFormat, SourceKind, SourceState, Theme as AppTheme, ThreadSummary,
    },
    export::suggested_filename,
    format::format_percent,
};
use gpui::{
    actions, div, prelude::*, px, App, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    MouseButton, PathPromptOptions, Render, SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputEvent, InputState},
    switch::Switch,
    v_flex, ActiveTheme, Disableable, Sizable, StyledExt,
};
use std::time::Duration;

actions!(main_window, [FocusSearch, CloseSettings]);

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct MainWindow {
    model: Entity<MonitorModel>,
    search_input: Entity<InputState>,
    focus_handle: FocusHandle,
    copied_thread_id: Option<String>,
    export_include_tools: bool,
    export_status: Option<(String, bool)>,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(model: Entity<MonitorModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜尋名稱、專案或 ID"));
        let focus_handle = cx.focus_handle();

        let model_sub = cx.subscribe_in(&model, window, |_this, _model, event, window, cx| {
            if let ModelChanged::ThemeChanged(theme) = event {
                apply_theme(theme, Some(window), cx);
            }
            cx.notify();
        });

        let model_for_input = model.clone();
        let input_sub = cx.subscribe(&search_input, move |_this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                model_for_input.update(cx, |m, cx| m.set_query(value, cx));
            }
        });

        let initial_theme = model.read(cx).preferences.theme.clone();
        apply_theme(&initial_theme, Some(window), cx);

        Self {
            model,
            search_input,
            focus_handle,
            copied_thread_id: None,
            export_include_tools: false,
            export_status: None,
            _subscriptions: vec![model_sub, input_sub],
        }
    }

    fn export_thread(
        &mut self,
        thread: ThreadSummary,
        format: ExportFormat,
        cx: &mut Context<Self>,
    ) {
        let default_dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let suggested = suggested_filename(&thread, format);
        let path_rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let state = self.model.read(cx).runtime_state();
        let include_tools = self.export_include_tools;

        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dest))) = path_rx.await else {
                return;
            };
            let dest_for_write = dest.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    state.export_thread(&thread, format, include_tools, &dest_for_write)
                })
                .await;

            let status = match result {
                Ok(()) => {
                    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("檔案");
                    (format!("已匯出：{name}"), false)
                }
                Err(err) => (format!("匯出失敗：{}", err.message), true),
            };
            let status_for_clear = status.clone();
            let _ = this.update(cx, |this, cx| {
                this.export_status = Some(status);
                cx.notify();
            });

            if !status_for_clear.1 {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.export_status.as_ref() == Some(&status_for_clear) {
                        this.export_status = None;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn copy_thread_id(&mut self, thread_id: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(thread_id.clone()));
        self.copied_thread_id = Some(thread_id.clone());
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                if this.copied_thread_id.as_deref() == Some(thread_id.as_str()) {
                    this.copied_thread_id = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choose_source(&mut self, source: SourceKind, cx: &mut Context<Self>) {
        let prompt = format!("選擇 {} 資料目錄", source.display_name());
        let paths_rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        let model = self.model.clone();
        cx.spawn(async move |_this, cx| {
            if let Ok(Ok(Some(paths))) = paths_rx.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = model.update(cx, |m, cx| m.set_source_root(source, path, cx));
                }
            }
        })
        .detach();
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.model
            .update(cx, |m, cx| m.set_query(String::new(), cx));
    }

    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
    }

    fn on_close_settings(
        &mut self,
        _: &CloseSettings,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model.update(cx, |m, cx| m.close_settings(cx));
    }
}

impl Focusable for MainWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let model = self.model.read(cx);
        let no_source = model.is_not_configured();
        let loading = model.loading;
        let settings_open = model.settings_open;
        let query = model.query.clone();
        let error = model.error.clone();
        let status = model.status.clone();
        let threads = model.threads.clone();
        let active_source = model.active_source();
        let visible_sources = model.preferences.enabled_sources_ordered();
        let selected_id = model.selected_id.clone();
        let selected = model.selected_thread().cloned();
        let pinned_id = model.preferences.pinned_thread_id.clone();
        let pinned_source = model.preferences.pinned_source.unwrap_or(SourceKind::Codex);
        let current_theme = model.preferences.theme.clone();
        let notifications_enabled = model.preferences.notifications_enabled;
        let compact_threshold = model.preferences.compact_threshold_for(active_source);

        let status_left = if matches!(status.state, SourceState::Indexing) {
            "索引建立中…".to_owned()
        } else {
            format!("{} 個對話", threads.len())
        };
        let status_right = if status.unreadable_files > 0 {
            format!("{} 個檔案異常", status.unreadable_files)
        } else {
            "唯讀".to_owned()
        };

        let sidebar = v_flex()
            .w(px(300.0))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text_base()
                                    .font_bold()
                                    .text_color(theme.foreground)
                                    .child("Context Matters"),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                format!("{} context monitor", active_source.display_name()),
                            )),
                    )
                    .child(
                        Button::new("settings-toggle")
                            .ghost()
                            .small()
                            .label("設定")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| m.toggle_settings(cx));
                            })),
                    ),
            )
            .when(visible_sources.len() > 1, |this| {
                let mut tabs = h_flex()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border);
                for source in visible_sources.iter().copied() {
                    let id = match source {
                        SourceKind::Codex => "source-codex",
                        SourceKind::Antigravity => "source-antigravity",
                    };
                    tabs = tabs.child(div().flex_1().child(source_button(
                        id,
                        source.display_name(),
                        active_source == source,
                        cx.listener(move |this, _, _, cx| {
                            this.model
                                .update(cx, |m, cx| m.set_active_source(source, cx));
                        }),
                    )));
                }
                this.child(tabs)
            })
            .when(!no_source, |this| {
                this.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(div().flex_1().child(Input::new(&self.search_input).small()))
                                .when(!query.is_empty(), |row| {
                                    row.child(
                                        Button::new("clear-search")
                                            .ghost()
                                            .xsmall()
                                            .label("×")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.clear_search(window, cx);
                                            })),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .justify_between()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(status_left)
                                .child(status_right),
                        ),
                )
            })
            .when_some(error, |this, err| {
                this.child(
                    div()
                        .mx_3()
                        .mt_2()
                        .p_2()
                        .rounded_md()
                        .bg(theme.danger)
                        .text_xs()
                        .text_color(theme.danger_foreground)
                        .child(err),
                )
            })
            .child(
                v_flex()
                    .id("thread-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_1()
                    .children(threads.into_iter().map(|thread| {
                        let id = thread.id.clone();
                        let is_selected = selected_id.as_deref() == Some(id.as_str());
                        let is_pinned = pinned_source == active_source
                            && pinned_id.as_deref() == Some(id.as_str());
                        let title = thread
                            .title
                            .clone()
                            .unwrap_or_else(|| "未命名對話".to_owned());
                        let subtitle = thread
                            .project
                            .clone()
                            .or_else(|| thread.model.clone())
                            .unwrap_or_else(|| match active_source {
                                SourceKind::Codex => "未知專案".to_owned(),
                                SourceKind::Antigravity => "Antigravity".to_owned(),
                            });
                        let percent = format_percent(thread.estimated_percent);
                        let risk = thread.compact_risk(compact_threshold);
                        let percent_color = match risk {
                            CompactRisk::Imminent => theme.danger_foreground,
                            CompactRisk::Warning => theme.warning_foreground,
                            CompactRisk::Safe => theme.muted_foreground,
                        };

                        div()
                            .id(SharedString::from(format!("thread-{}", id)))
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if is_selected {
                                theme.accent
                            } else {
                                theme.transparent
                            })
                            .hover(|s| s.bg(theme.accent))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model
                                    .update(cx, |m, cx| m.select_thread(id.clone(), cx));
                            }))
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_medium()
                                                    .text_color(theme.foreground)
                                                    .truncate()
                                                    .child(title),
                                            )
                                            .when(is_pinned, |row| {
                                                row.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.primary)
                                                        .child("●"),
                                                )
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(div().truncate().child(subtitle))
                                            .child(
                                                div()
                                                    .text_color(percent_color)
                                                    .when(risk == CompactRisk::Imminent, |d| {
                                                        d.font_semibold()
                                                    })
                                                    .child(percent),
                                            ),
                                    ),
                            )
                    })),
            );

        let main_content = if no_source {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .p_8()
                .child(
                    div()
                        .text_xl()
                        .font_bold()
                        .text_color(theme.foreground)
                        .child(format!("選擇 {} 資料目錄", active_source.display_name())),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "資料只會在這台 Mac 上以唯讀方式解析。預設通常位於 {}。",
                            active_source.default_root_hint()
                        )),
                )
                .child(
                    Button::new("choose-source-empty")
                        .primary()
                        .label("選擇目錄")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_source(active_source, cx);
                        })),
                )
                .into_any_element()
        } else if let Some(thread) = selected {
            let thread_id = thread.id.clone();
            let thread_id_for_copy = thread.id.clone();
            let is_pinned =
                pinned_source == active_source && pinned_id.as_deref() == Some(thread_id.as_str());
            let is_copied = self.copied_thread_id.as_deref() == Some(thread_id.as_str());
            let selected_breakdown = self.model.read(cx).selected_breakdown.clone();
            let model_handle = self.model.clone();
            let on_copy_id = cx.listener(move |this, _: &(), _window, cx| {
                this.copy_thread_id(thread_id_for_copy.clone(), cx);
            });
            let on_toggle_include_tools = cx.listener(|this, checked: &bool, _window, cx| {
                this.export_include_tools = *checked;
                cx.notify();
            });
            let thread_for_md = thread.clone();
            let on_export_md = cx.listener(move |this, _: &(), _window, cx| {
                this.export_thread(thread_for_md.clone(), ExportFormat::Markdown, cx);
            });
            let thread_for_json = thread.clone();
            let on_export_json = cx.listener(move |this, _: &(), _window, cx| {
                this.export_thread(thread_for_json.clone(), ExportFormat::Json, cx);
            });
            div()
                .id("detail-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(render_thread_detail(
                    &thread,
                    selected_breakdown.as_ref(),
                    is_pinned,
                    is_copied,
                    self.export_include_tools,
                    self.export_status.as_ref(),
                    compact_threshold,
                    move |_window, cx| {
                        model_handle.update(cx, |m, cx| m.toggle_pin(thread_id.clone(), cx));
                    },
                    move |window, cx| {
                        on_copy_id(&(), window, cx);
                    },
                    move |checked, window, cx| {
                        on_toggle_include_tools(&checked, window, cx);
                    },
                    move |window, cx| {
                        on_export_md(&(), window, cx);
                    },
                    move |window, cx| {
                        on_export_json(&(), window, cx);
                    },
                    cx,
                ))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .p_8()
                .child(
                    div()
                        .text_lg()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(if query.is_empty() {
                            "找不到可辨識的主對話"
                        } else {
                            "沒有符合的對話"
                        }),
                )
                .child(div().text_sm().text_color(theme.muted_foreground).child(
                    if query.is_empty() {
                        "可重新掃描，或在設定中選擇其他資料目錄。"
                    } else {
                        "請修改或清除搜尋條件。"
                    },
                ))
                .into_any_element()
        };

        let main_pane = v_flex()
            .flex_1()
            .h_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .justify_end()
                    .items_center()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .when(!no_source, |this| {
                        this.child(
                            Button::new("rescan-btn")
                                .ghost()
                                .small()
                                .disabled(loading)
                                .label(if loading {
                                    "掃描中…"
                                } else {
                                    "重新掃描"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.rescan(cx));
                                })),
                        )
                    }),
            )
            .child(main_content);

        let settings_backdrop = settings_open.then(|| {
            div()
                .id("settings-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.model.update(cx, |m, cx| m.close_settings(cx));
                        cx.stop_propagation();
                    }),
                )
        });

        let settings_popover = settings_open.then(|| {
            let source_roots: Vec<(SourceKind, Option<String>)> = SourceKind::ALL
                .into_iter()
                .map(|source| (source, self.model.read(cx).source_root(source)))
                .collect();
            let home_dir = std::env::var("HOME").ok();

            v_flex()
                .absolute()
                .top(px(56.0))
                .left(px(16.0))
                .w(px(300.0))
                .gap_3()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child("設定"),
                        )
                        .child(
                            Button::new("close-settings")
                                .ghost()
                                .xsmall()
                                .label("×")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.update(cx, |m, cx| m.close_settings(cx));
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Agent 與資料目錄"),
                        )
                        .child({
                            let mut list = v_flex().gap_2();
                            for (source, root) in source_roots {
                                let enabled = visible_sources.contains(&source);
                                let is_last_enabled = enabled && visible_sources.len() <= 1;
                                let (switch_id, dir_btn_id) = match source {
                                    SourceKind::Codex => {
                                        ("toggle-source-codex", "change-source-dir-codex")
                                    }
                                    SourceKind::Antigravity => (
                                        "toggle-source-antigravity",
                                        "change-source-dir-antigravity",
                                    ),
                                };
                                let display_path = match root {
                                    Some(path) => {
                                        if let Some(home) = home_dir.as_deref() {
                                            if let Some(rest) = path.strip_prefix(home) {
                                                format!("~{rest}")
                                            } else {
                                                path
                                            }
                                        } else {
                                            path
                                        }
                                    }
                                    None => "尚未設定資料目錄".to_string(),
                                };
                                let item = v_flex()
                                    .gap_1()
                                    .p_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Switch::new(switch_id)
                                                    .small()
                                                    .checked(enabled)
                                                    .disabled(is_last_enabled)
                                                    .label(source.display_name())
                                                    .on_click(cx.listener(
                                                        move |this, checked, _, cx| {
                                                            let next = *checked;
                                                            this.model.update(cx, |m, cx| {
                                                                m.set_source_enabled(
                                                                    source, next, cx,
                                                                )
                                                            });
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new(dir_btn_id)
                                                    .xsmall()
                                                    .label("變更目錄")
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.choose_source(source, cx);
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(display_path),
                                    );
                                list = list.child(item);
                            }
                            list
                        }),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("外觀"),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(theme_button(
                                    "theme-system",
                                    "跟隨系統",
                                    matches!(current_theme, AppTheme::System),
                                    cx.listener(|this, _, _, cx| {
                                        this.model
                                            .update(cx, |m, cx| m.set_theme(AppTheme::System, cx));
                                    }),
                                ))
                                .child(theme_button(
                                    "theme-light",
                                    "淺色",
                                    matches!(current_theme, AppTheme::Light),
                                    cx.listener(|this, _, _, cx| {
                                        this.model
                                            .update(cx, |m, cx| m.set_theme(AppTheme::Light, cx));
                                    }),
                                ))
                                .child(theme_button(
                                    "theme-dark",
                                    "深色",
                                    matches!(current_theme, AppTheme::Dark),
                                    cx.listener(|this, _, _, cx| {
                                        this.model
                                            .update(cx, |m, cx| m.set_theme(AppTheme::Dark, cx));
                                    }),
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("macOS Compact 通知"),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(theme_button(
                                    "notify-on",
                                    "開啟",
                                    notifications_enabled,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.set_notifications_enabled(true, cx)
                                        });
                                    }),
                                ))
                                .child(theme_button(
                                    "notify-off",
                                    "關閉",
                                    !notifications_enabled,
                                    cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.set_notifications_enabled(false, cx)
                                        });
                                    }),
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{} 警戒門檻", active_source.display_name())),
                        )
                        .child({
                            let presets: [(&'static str, &'static str, f64); 3] =
                                match active_source {
                                    SourceKind::Codex => [
                                        ("thr-80", "80%", 80.0),
                                        ("thr-85", "85%", 85.0),
                                        ("thr-90", "90%", 90.0),
                                    ],
                                    SourceKind::Antigravity => [
                                        ("thr-70", "70%", 70.0),
                                        ("thr-75", "75%", 75.0),
                                        ("thr-80", "80%", 80.0),
                                    ],
                                };
                            let mut row = h_flex().gap_1();
                            for (id, label, value) in presets {
                                let active = (compact_threshold - value).abs() < 0.5;
                                row = row.child(theme_button(
                                    id,
                                    label,
                                    active,
                                    cx.listener(move |this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.set_compact_threshold(active_source, value, cx)
                                        });
                                    }),
                                ));
                            }
                            row
                        }),
                )
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .pt_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Context Matters")
                        .child(format!("v{APP_VERSION}")),
                )
        });

        div()
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_close_settings))
            .child(h_flex().size_full().child(sidebar).child(main_pane))
            .children(settings_backdrop)
            .children(settings_popover)
    }
}

fn source_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let btn = Button::new(id)
        .xsmall()
        .w_full()
        .label(label)
        .on_click(on_click);
    if active {
        btn.primary()
    } else {
        btn.ghost()
    }
}

fn theme_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let btn = Button::new(id).xsmall().label(label).on_click(on_click);
    if active {
        btn.primary()
    } else {
        btn
    }
}
