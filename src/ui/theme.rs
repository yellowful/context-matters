use std::rc::Rc;

use context_matters::domain::Theme as AppTheme;
use gpui::{App, SharedString, Window, WindowAppearance};
use gpui_component::theme::{Theme, ThemeConfig, ThemeConfigColors, ThemeMode};

fn s(value: &'static str) -> Option<SharedString> {
    Some(SharedString::from(value))
}

pub fn dark_theme_config() -> ThemeConfig {
    let mut colors = ThemeConfigColors::default();
    colors.background = s("#08090a");
    colors.foreground = s("#f7f8f8");
    colors.muted = s("#1c1c1f");
    colors.muted_foreground = s("#8a8f98");
    colors.border = s("#23252a");
    colors.input = s("#34343a");
    colors.ring = s("#5e6ad2");
    colors.caret = s("#5e6ad2");
    colors.primary = s("#5e6ad2");
    colors.primary_hover = s("#6e7ae2");
    colors.primary_active = s("#4e5ac2");
    colors.primary_foreground = s("#f7f8f8");
    colors.secondary = s("#1c1c1f");
    colors.secondary_hover = s("#26272b");
    colors.secondary_active = s("#2e2f34");
    colors.secondary_foreground = s("#f7f8f8");
    colors.accent = s("#1c1c1f");
    colors.accent_foreground = s("#f7f8f8");
    colors.popover = s("#141517");
    colors.popover_foreground = s("#f7f8f8");
    colors.group_box = s("#141517");
    colors.group_box_foreground = s("#f7f8f8");
    colors.group_box_title_foreground = s("#8a8f98");
    colors.sidebar = s("#08090a");
    colors.sidebar_foreground = s("#8a8f98");
    colors.sidebar_border = s("#23252a");
    colors.sidebar_accent = s("#1c1c1f");
    colors.sidebar_accent_foreground = s("#f7f8f8");
    colors.sidebar_primary = s("#5e6ad2");
    colors.sidebar_primary_foreground = s("#f7f8f8");
    colors.list = s("#141517");
    colors.list_hover = s("#1c1c1f");
    colors.list_active = s("#1c1c1f");
    colors.list_active_border = s("#23252a");
    colors.title_bar = s("#08090a");
    colors.title_bar_border = s("#23252a");
    colors.danger = s("#eb5757");
    colors.danger_foreground = s("#eb5757");
    colors.warning = s("#f0bf00");
    colors.warning_foreground = s("#f0bf00");
    colors.success = s("#27a644");
    colors.info = s("#4ea7fc");

    ThemeConfig {
        is_default: true,
        name: SharedString::from("Linear Docs Dark"),
        mode: ThemeMode::Dark,
        font_size: Some(15.0),
        mono_font_size: Some(12.25),
        radius: Some(8),
        radius_lg: Some(12),
        shadow: Some(false),
        colors,
        ..Default::default()
    }
}

pub fn light_theme_config() -> ThemeConfig {
    let mut colors = ThemeConfigColors::default();
    colors.background = s("#ffffff");
    colors.foreground = s("#111214");
    colors.muted = s("#f1f2f4");
    colors.muted_foreground = s("#636871");
    colors.border = s("#e2e4e9");
    colors.input = s("#e2e4e9");
    colors.ring = s("#5e6ad2");
    colors.caret = s("#5e6ad2");
    colors.primary = s("#5e6ad2");
    colors.primary_hover = s("#4e5ac2");
    colors.primary_active = s("#434eb0");
    colors.primary_foreground = s("#ffffff");
    colors.secondary = s("#f1f2f4");
    colors.secondary_hover = s("#e6e8ec");
    colors.secondary_active = s("#dcdfe4");
    colors.secondary_foreground = s("#111214");
    colors.accent = s("#f1f2f4");
    colors.accent_foreground = s("#111214");
    colors.popover = s("#ffffff");
    colors.popover_foreground = s("#111214");
    colors.group_box = s("#f7f8f9");
    colors.group_box_foreground = s("#111214");
    colors.group_box_title_foreground = s("#636871");
    colors.sidebar = s("#f7f8f9");
    colors.sidebar_foreground = s("#525760");
    colors.sidebar_border = s("#e2e4e9");
    colors.sidebar_accent = s("#ebedf0");
    colors.sidebar_accent_foreground = s("#111214");
    colors.sidebar_primary = s("#5e6ad2");
    colors.sidebar_primary_foreground = s("#ffffff");
    colors.list = s("#ffffff");
    colors.list_hover = s("#f1f2f4");
    colors.list_active = s("#ebedf0");
    colors.list_active_border = s("#e2e4e9");
    colors.title_bar = s("#f7f8f9");
    colors.title_bar_border = s("#e2e4e9");
    colors.danger = s("#d93838");
    colors.danger_foreground = s("#d93838");
    colors.warning = s("#b58900");
    colors.warning_foreground = s("#b58900");
    colors.success = s("#1f8a38");
    colors.info = s("#2b7de9");

    ThemeConfig {
        is_default: true,
        name: SharedString::from("Linear Docs Light"),
        mode: ThemeMode::Light,
        font_size: Some(15.0),
        mono_font_size: Some(12.25),
        radius: Some(8),
        radius_lg: Some(12),
        shadow: Some(false),
        colors,
        ..Default::default()
    }
}

pub fn apply_theme(theme: &AppTheme, window: Option<&mut Window>, cx: &mut App) {
    let mode = match theme {
        AppTheme::Light => ThemeMode::Light,
        AppTheme::Dark => ThemeMode::Dark,
        AppTheme::System => match cx.window_appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
            _ => ThemeMode::Light,
        },
    };
    {
        let global_theme = Theme::global_mut(cx);
        global_theme.dark_theme = Rc::new(dark_theme_config());
        global_theme.light_theme = Rc::new(light_theme_config());
    }
    Theme::change(mode, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_theme_matches_linear_docs_taste() {
        let cfg = dark_theme_config();
        assert_eq!(cfg.mode, ThemeMode::Dark);
        assert_eq!(cfg.shadow, Some(false));
        assert_eq!(cfg.radius, Some(8));
        assert_eq!(cfg.radius_lg, Some(12));
        assert_eq!(cfg.colors.background, s("#08090a"));
        assert_eq!(cfg.colors.border, s("#23252a"));
        assert_eq!(cfg.colors.foreground, s("#f7f8f8"));
        assert_eq!(cfg.colors.muted_foreground, s("#8a8f98"));
        assert_eq!(cfg.colors.primary, s("#5e6ad2"));
    }

    #[test]
    fn light_theme_shares_geometry_and_accent() {
        let cfg = light_theme_config();
        assert_eq!(cfg.mode, ThemeMode::Light);
        assert_eq!(cfg.shadow, Some(false));
        assert_eq!(cfg.radius, Some(8));
        assert_eq!(cfg.radius_lg, Some(12));
        assert_eq!(cfg.colors.primary, s("#5e6ad2"));
        assert_eq!(cfg.colors.border, s("#e2e4e9"));
    }
}
