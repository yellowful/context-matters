use crate::{
    domain::{
        AppError, Preferences, PreferencesPatch, SourceStatus, Theme, ThreadPage, ThreadSummary,
    },
    runtime::{self, AppState},
};
use std::{fs, path::PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
pub fn get_source_status(state: State<'_, AppState>) -> SourceStatus {
    state.snapshot().status
}

#[tauri::command]
pub fn get_preferences(state: State<'_, AppState>) -> Preferences {
    state.preferences()
}

#[tauri::command]
pub fn list_threads(
    query: String,
    cursor: Option<String>,
    limit: usize,
    state: State<'_, AppState>,
) -> Result<ThreadPage, AppError> {
    let snapshot = state.snapshot();
    let query = query.trim().to_lowercase();
    let offset = cursor
        .as_deref()
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| AppError::new("invalid_cursor", "分頁游標無效。"))?;
    let limit = limit.clamp(1, 200);
    let matches: Vec<_> = snapshot
        .threads
        .into_iter()
        .filter(|thread| {
            query.is_empty()
                || thread.id.to_lowercase().contains(&query)
                || thread
                    .title
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
                || thread
                    .cwd
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
                || thread
                    .project
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&query)
        })
        .collect();
    let items = matches.iter().skip(offset).take(limit).cloned().collect();
    let next_offset = offset.saturating_add(limit);
    Ok(ThreadPage {
        items,
        next_cursor: (next_offset < matches.len()).then(|| next_offset.to_string()),
        revision: snapshot.status.revision,
    })
}

#[tauri::command]
pub fn get_thread_snapshot(
    thread_id: String,
    state: State<'_, AppState>,
) -> Result<ThreadSummary, AppError> {
    state
        .snapshot()
        .threads
        .into_iter()
        .find(|thread| thread.id == thread_id)
        .ok_or_else(|| AppError::new("thread_not_found", "找不到指定的對話。"))
}

#[tauri::command]
pub fn set_source_root(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SourceStatus, AppError> {
    let requested = PathBuf::from(path);
    if !requested.is_absolute() {
        return Err(AppError::new("invalid_source", "資料目錄必須是絕對路徑。"));
    }
    let canonical = fs::canonicalize(&requested)
        .map_err(|_| AppError::new("source_unreadable", "資料目錄不存在或無法讀取。"))?;
    crate::sources::scan_source(&canonical)?;
    let mut preferences = state.preferences();
    preferences.source_root = Some(canonical.to_string_lossy().into_owned());
    state.set_preferences(preferences.clone())?;
    app.emit("preferences-updated", &preferences).ok();
    runtime::rescan_and_publish(&app, &state)?;
    runtime::start_watcher(app, state.inner().shared())?;
    Ok(state.snapshot().status)
}

#[tauri::command]
pub fn rescan_source(app: AppHandle, state: State<'_, AppState>) -> Result<SourceStatus, AppError> {
    runtime::rescan_and_publish(&app, &state)?;
    Ok(state.snapshot().status)
}

#[tauri::command]
pub fn set_pinned_thread(
    thread_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Preferences, AppError> {
    let mut preferences = state.preferences();
    preferences.pinned_thread_id = thread_id;
    state.set_preferences(preferences.clone())?;
    app.emit("preferences-updated", &preferences).ok();
    crate::desktop::update_tray_title(&app, &state.inner().shared());
    Ok(preferences)
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    if let Some(quick) = app.get_webview_window("quick") {
        quick.hide().ok();
    }
    if let Some(main) = app.get_webview_window("main") {
        main.unminimize().ok();
        main.show().ok();
        main.set_focus().ok();
    }
}

#[tauri::command]
pub fn hide_quick_panel(app: AppHandle) {
    if let Some(quick) = app.get_webview_window("quick") {
        quick.hide().ok();
    }
}

#[tauri::command]
pub fn update_preferences(
    patch: PreferencesPatch,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Preferences, AppError> {
    let mut preferences = state.preferences();
    if let Some(theme) = patch.theme {
        preferences.theme = match theme {
            Theme::System => Theme::System,
            Theme::Light => Theme::Light,
            Theme::Dark => Theme::Dark,
        };
    }
    if let Some(pinned) = patch.pinned_thread_id {
        preferences.pinned_thread_id = pinned;
    }
    state.set_preferences(preferences.clone())?;
    app.emit("preferences-updated", &preferences).ok();
    Ok(preferences)
}
