mod commands;
mod desktop;
mod domain;
mod index;
mod runtime;
mod sources;

use crate::{index::Store, runtime::AppState};
use std::fs;
use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&data_dir)?;
            let store = Store::open(&data_dir.join("context-matters.sqlite"))
                .map_err(|error| Box::<dyn std::error::Error>::from(error.message))?;
            let mut preferences = store
                .load_preferences()
                .map_err(|error| Box::<dyn std::error::Error>::from(error.message))?;
            if preferences.source_root.is_none() {
                let candidate = std::env::var_os("CODEX_HOME")
                    .map(Into::into)
                    .or_else(|| dirs::home_dir().map(|home| home.join(".codex")));
                if let Some(candidate) =
                    candidate.filter(|path: &std::path::PathBuf| path.join("sessions").is_dir())
                {
                    preferences.source_root = Some(candidate.to_string_lossy().into_owned());
                    store
                        .save_preferences(&preferences)
                        .map_err(|error| Box::<dyn std::error::Error>::from(error.message))?;
                }
            }
            let cached = store
                .load_threads()
                .map_err(|error| Box::<dyn std::error::Error>::from(error.message))?;
            let state = AppState::new(store, preferences, cached);
            app.manage(state.clone());
            desktop::setup_tray(app)?;
            if state.preferences().source_root.is_some() {
                runtime::rescan_and_publish(app.handle(), &state).ok();
                runtime::start_watcher(app.handle().clone(), state.shared()).ok();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_source_status,
            commands::set_source_root,
            commands::list_threads,
            commands::get_thread_snapshot,
            commands::set_pinned_thread,
            commands::get_preferences,
            commands::update_preferences,
            commands::rescan_source,
            commands::show_main_window,
            commands::hide_quick_panel,
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                window.hide().ok();
            }
            tauri::WindowEvent::Focused(false) if window.label() == "quick" => {
                window.hide().ok();
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Context Matters");
}
