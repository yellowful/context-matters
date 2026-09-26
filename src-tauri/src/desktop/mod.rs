use crate::runtime::Inner;
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Manager,
};

pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "開啟 Context Matters", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "結束應用程式", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut builder = TrayIconBuilder::with_id("context-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Context Matters")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(window) = tray.app_handle().get_webview_window("quick") {
                    let visible = window.is_visible().unwrap_or(false);
                    if visible {
                        window.hide().ok();
                    } else {
                        window.show().ok();
                        window.set_focus().ok();
                    }
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone()).icon_as_template(true);
    }
    builder.build(app)?;
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    if let Some(quick) = app.get_webview_window("quick") {
        quick.hide().ok();
    }
    if let Some(main) = app.get_webview_window("main") {
        main.unminimize().ok();
        main.show().ok();
        main.set_focus().ok();
    }
}

pub fn update_tray_title(app: &AppHandle, inner: &Arc<Inner>) {
    let pinned = inner
        .preferences
        .read()
        .expect("preferences lock poisoned")
        .pinned_thread_id
        .clone();
    let title = pinned.and_then(|id| {
        inner
            .data
            .read()
            .expect("state lock poisoned")
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .and_then(|thread| thread.estimated_percent)
            .map(|percent| format!("{percent:.0}%"))
    });
    if let Some(tray) = app.tray_by_id("context-tray") {
        match title {
            Some(title) => {
                tray.set_title(Some(title)).ok();
            }
            None => {
                tray.set_title(None::<&str>).ok();
            }
        }
    }
}
