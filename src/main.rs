mod desktop;
mod ui;

use context_matters::{
    domain::SourceKind,
    index::Store,
    runtime::{AppState, RuntimeEvent},
    sources::detect_default_root,
};
use desktop::{
    notify::send_compact_alert,
    tray::{TrayCommand, TrayController},
};
use gpui::{
    actions, px, size, App, AppContext, Application, Bounds, Entity, KeyBinding, Menu, MenuItem,
    WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use gpui_component::Root;
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{mpsc, Arc},
    time::Duration,
};
use ui::{
    main_window::{CloseSettings, FocusSearch, MainWindow},
    model::MonitorModel,
    quick_panel::QuickPanel,
};

actions!(context_matters, [Quit]);

fn app_data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dev.contextmatters.desktop")
}

fn open_main_window(model: Entity<MonitorModel>, cx: &mut App) -> Option<WindowHandle<Root>> {
    let bounds = Bounds::centered(None, size(px(1000.0), px(700.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(360.0), px(560.0))),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title("Context Matters");
            let view = cx.new(|cx| MainWindow::new(model, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
    .ok()
}

fn open_quick_panel(
    model: Entity<MonitorModel>,
    on_open_main: Arc<dyn Fn(&mut App) + Send + Sync>,
    cx: &mut App,
) -> Option<WindowHandle<Root>> {
    let bounds = Bounds::centered(None, size(px(360.0), px(285.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            titlebar: None,
            is_resizable: false,
            ..Default::default()
        },
        move |window, cx| {
            let view = cx.new(|cx| QuickPanel::new(model, on_open_main, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
    .ok()
}

fn main() {
    let data_dir = app_data_dir();
    let _ = fs::create_dir_all(&data_dir);
    let store = Store::open(&data_dir.join("context-matters.sqlite"))
        .expect("failed to open Context Matters SQLite store");
    let mut preferences = store
        .load_preferences()
        .expect("failed to load preferences");

    let mut prefs_changed = false;
    for source in SourceKind::ALL {
        if preferences.root_for(source).is_none() {
            if let Some(candidate) = detect_default_root(source) {
                preferences.set_root_for(source, Some(candidate.to_string_lossy().into_owned()));
                prefs_changed = true;
            }
        }
    }
    if preferences.ensure_valid_active_source() {
        prefs_changed = true;
    }
    if prefs_changed {
        let _ = store.save_preferences(&preferences);
    }

    let mut cached = HashMap::new();
    for source in SourceKind::ALL {
        cached.insert(source, store.load_threads(source).unwrap_or_default());
    }
    let (event_tx, event_rx) = mpsc::channel::<RuntimeEvent>();
    let state = AppState::new(
        store,
        preferences,
        cached,
        Arc::new(move |event| {
            let _ = event_tx.send(event);
        }),
    );

    for source in SourceKind::ALL {
        let prefs = state.preferences();
        if prefs.is_source_enabled(source) && prefs.root_for(source).is_some() {
            let bg_state = state.clone();
            std::thread::spawn(move || {
                let _ = bg_state.rescan_and_publish(source);
            });
            let _ = state.start_watcher(source);
        }
    }

    let app = Application::new().with_assets(gpui_component_assets::Assets);
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-k", FocusSearch, None),
            KeyBinding::new("escape", CloseSettings, None),
        ]);
        cx.set_menus(vec![Menu {
            name: "Context Matters".into(),
            items: vec![MenuItem::action("Quit Context Matters", Quit)],
        }]);

        let model = cx.new(|_| MonitorModel::new(state.clone()));

        let (tray_tx, tray_rx) = mpsc::channel::<TrayCommand>();
        let tray = TrayController::setup(tray_tx).ok();
        if let Some(ref tray) = tray {
            tray.set_title(state.pinned_percent_label().as_deref());
        }

        let main_window: Rc<RefCell<Option<WindowHandle<Root>>>> =
            Rc::new(RefCell::new(open_main_window(model.clone(), cx)));
        let quick_window: Rc<RefCell<Option<WindowHandle<Root>>>> = Rc::new(RefCell::new(None));

        let open_main_cb: Arc<dyn Fn(&mut App) + Send + Sync> = {
            let model = model.clone();
            Arc::new(move |cx: &mut App| {
                cx.activate(true);
                let _ = open_main_window(model.clone(), cx);
            })
        };

        let model_for_loop = model.clone();
        let state_for_loop = state.clone();
        let main_for_loop = Rc::clone(&main_window);
        let quick_for_loop = Rc::clone(&quick_window);
        cx.spawn(async move |cx| {
            let _tray_guard = tray;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;

                while let Ok(event) = event_rx.try_recv() {
                    if let RuntimeEvent::CompactAlert {
                        source,
                        ref title,
                        percent,
                        turns_left,
                        ..
                    } = event
                    {
                        send_compact_alert(source, title, percent, turns_left);
                        continue;
                    }
                    let _ = model_for_loop.update(cx, |m, cx| m.handle_runtime_event(event, cx));
                    if let Some(ref tray) = _tray_guard {
                        tray.set_title(state_for_loop.pinned_percent_label().as_deref());
                    }
                }

                while let Ok(cmd) = tray_rx.try_recv() {
                    match cmd {
                        TrayCommand::ToggleQuickPanel => {
                            let _ = cx.update(|cx| {
                                let existing = quick_for_loop.borrow_mut().take();
                                if let Some(handle) = existing {
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.remove_window();
                                    });
                                } else {
                                    cx.activate(true);
                                    let handle = open_quick_panel(
                                        model_for_loop.clone(),
                                        Arc::clone(&open_main_cb),
                                        cx,
                                    );
                                    *quick_for_loop.borrow_mut() = handle;
                                }
                            });
                        }
                        TrayCommand::ShowMainWindow => {
                            let _ = cx.update(|cx| {
                                if let Some(handle) = quick_for_loop.borrow_mut().take() {
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.remove_window();
                                    });
                                }
                                cx.activate(true);
                                let still_open = main_for_loop
                                    .borrow()
                                    .as_ref()
                                    .is_some_and(|h| h.update(cx, |_, _, _| {}).is_ok());
                                if !still_open {
                                    *main_for_loop.borrow_mut() =
                                        open_main_window(model_for_loop.clone(), cx);
                                }
                            });
                        }
                        TrayCommand::QuitApp => {
                            let _ = cx.update(|cx| cx.quit());
                            return;
                        }
                    }
                }
            }
        })
        .detach();

        cx.activate(true);
    });
}
