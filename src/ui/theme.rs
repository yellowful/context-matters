use context_matters::domain::Theme as AppTheme;
use gpui::{App, Window, WindowAppearance};
use gpui_component::theme::{Theme, ThemeMode};

pub fn apply_theme(theme: &AppTheme, window: Option<&mut Window>, cx: &mut App) {
    let mode = match theme {
        AppTheme::Light => ThemeMode::Light,
        AppTheme::Dark => ThemeMode::Dark,
        AppTheme::System => match cx.window_appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
            _ => ThemeMode::Light,
        },
    };
    Theme::change(mode, window, cx);
}
